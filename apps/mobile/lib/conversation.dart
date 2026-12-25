import 'dart:async';
import 'dart:math';

import 'package:flutter/rendering.dart'
    show RenderSliver, RenderViewportBase, SliverMultiBoxAdaptorParentData;
import 'package:flutter/semantics.dart' show SemanticsService;
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'bookmarks.dart';
import 'channels.dart';
import 'commands.dart';
import 'core.dart';
import 'dates.dart';
import 'files.dart';
import 'form.dart';
import 'links.dart';
import 'message.dart';
import 'parts.dart';
import 'src/rust/api/actions.dart' as rust;
import 'src/rust/api/rows.dart';
import 'transitions.dart';

/// Opens a channel, or the thread [rootId] starts. Its messages come from the
/// phone in a few milliseconds, so it waits for them: the screen slides in
/// whole and nothing on it moves afterwards. What the phone does not have
/// shows up when it arrives.
///
/// With [showing] it opens at that message, which can take the server a
/// moment.
Future<void> openConversation(
  BuildContext context,
  ChannelRow channel, {
  String rootId = '',
  String showing = '',
  bool replace = false,
}) async {
  final core = Core.read(context);
  if (core.opening) return;
  core.opening = true;
  // Reading a channel can move the row that was tapped to another section, so
  // what goes on is up to the screen, not the row.
  final from = ModalRoute.of(context);
  if (from != null) context = Navigator.of(context).context;
  final workspace = core.workspace;
  // Another account can open meanwhile, and this channel is not there.
  bool goesOn() => context.mounted && (from?.isActive ?? true) && core.workspace == workspace;
  final isThread = rootId.isNotEmpty;
  final id = isThread ? rootId : channel.id;
  List<PostRow>? posts() => isThread ? core.threads[id] : core.channels[id];
  final open = core.screens.update(id, (screens) => screens + 1, ifAbsent: () => 1);
  try {
    if (open == 1) {
      unawaited(isThread ? rust.openThread(rootId: id) : rust.openChannel(channelId: id));
    } else {
      // The screen that has it open keeps what it shows.
      core.look();
      await WidgetsBinding.instance.endOfFrame;
    }
    bool answered() => posts() != null || core.notLoaded.contains(id);
    await core.until(answered, const Duration(milliseconds: 250));
    if (showing.isNotEmpty && !isThread) {
      bool there() => posts()?.any((post) => post.id == showing) ?? false;
      if (!there()) {
        var gaveUp = false;
        final notShown = core.notShown.stream.listen((id) {
          gaveUp |= id == channel.id;
          core.look();
        });
        rust.showMessage(channelId: channel.id, postId: showing);
        await core.until(
          () => there() || gaveUp || core.inThread.containsKey(showing),
          const Duration(seconds: 5),
        );
        unawaited(notShown.cancel());
      }
      if (!there()) {
        // Its thread is the one place that can still show it.
        _close(core, channel, '');
        core.opening = false;
        if (goesOn() && context.mounted) {
          final rootId = core.inThread[showing] ?? showing;
          await openConversation(context, channel, rootId: rootId, replace: replace);
        }
        return;
      }
    }
    // The pictures on its first screen, so none of them blinks.
    final all = posts() ?? const <PostRow>[];
    final at = all.indexWhere((post) => post.id == showing);
    final first = (at < 0 ? all : all.take(at + 8)).toList().reversed.take(16).toList();
    final files = [
      for (final post in first) ...[
        ...post.images,
        ...writtenImages(post.blocks),
        ?switch (post.preview) {
          Preview_Page(:final image) => image,
          Preview_Picture(:final image) => image,
          _ => null,
        },
      ],
    ];
    bool loaded() =>
        first.every((post) => core.avatars.containsKey(post.userId)) &&
        files.map(core.image).every((bytes) => bytes != null);
    await core.until(loaded, const Duration(milliseconds: 100));
    if (context.mounted) {
      await Future.wait([
        for (final picture in [
          for (final bytes in {for (final post in first) core.avatars[post.userId]})
            if (bytes != null) MemoryImage(bytes),
          for (final file in files)
            if (core.image(file) case final bytes?) inMessage(bytes),
        ])
          precacheImage(picture, context, onError: (_, _) {}),
      ]).timeout(const Duration(milliseconds: 100), onTimeout: () => const []);
    }
  } finally {
    core.opening = false;
  }
  if (!goesOn() || !context.mounted) return _close(core, channel, rootId);
  final route = BuiltFirstRoute(
    builder: (_) => Conversation(channel: channel, rootId: rootId, showing: showing),
  );
  unawaited(replace ? Navigator.pushReplacement(context, route) : Navigator.push(context, route));
}

/// Forgets the messages here too, so that it opens next on what it has then.
/// With another screen below that shows the same, they stay.
void _close(MattyCore core, ChannelRow channel, String rootId) {
  final id = rootId.isEmpty ? channel.id : rootId;
  if (core.screens.remove(id) case final screens? when screens > 1) {
    core.screens[id] = screens - 1;
    if (core.away.contains(id)) rust.showNewest(channelId: id);
    return;
  }
  if (rootId.isEmpty) {
    core.channels.remove(channel.id);
    core.notLoaded.remove(channel.id);
    rust.closeChannel(channelId: channel.id);
  } else {
    core.threads.remove(rootId);
    core.notLoaded.remove(rootId);
    rust.closeThread(rootId: rootId);
  }
}

/// A channel's messages, or one thread's when [rootId] names its first
/// message, with the box to write another. [openConversation] opens it.
class const Conversation({
  super.key,
  required final ChannelRow channel,
  final String rootId = '',

  /// The message it opens at, when that is not the newest.
  final String showing = '',
}) extends StatefulWidget {
  @override
  State<Conversation> createState() => _ConversationState();
}

class _ConversationState extends State<Conversation> {
  /// The oldest message when older ones were last asked for.
  String? _askedBefore;

  bool get _isThread => widget.rootId.isNotEmpty;

  /// The messages stop short of the newest.
  bool get _away => !_isThread && _core.away.contains(widget.channel.id);

  /// The message the list keeps in its place while more come on both sides of
  /// it. Without one the list keeps to the newest.
  late String? _center = _isThread || widget.showing.isEmpty ? null : widget.showing;

  /// How far up the screen that message is, from 0 to 1.
  double _anchor = .5;
  var _older = GlobalKey();
  var _newer = GlobalKey();
  final _list = GlobalKey();

  /// The message at the bottom of the screen and how far up it is, while the
  /// list is laid out with others than before.
  (String, double)? _kept;

  String? _askedAfter;
  late String _lit = widget.showing;

  /// The message whose text is being changed, as it was before.
  PostRow? _editing;

  /// The new text is on its way to the server.
  bool _saving = false;

  /// There were messages once. A thread that has none after that was deleted.
  bool _shown = false;

  /// Whether the channel's bookmarks are above its messages. They can arrive
  /// after the screen opened, and then come in only where nothing moves: over
  /// messages that hang from the bottom.
  bool? _hasBookmarks;

  late final MattyCore _core;

  /// The workspace this is in. Another can open while this screen closes.
  late final int _workspace;
  bool get _isOpen => _core.workspace == _workspace;
  late final Place _place = (channel: widget.channel.id, root: widget.rootId);
  late final StreamSubscription<String> _failures;
  final _composer = GlobalKey<_ComposerState>();
  late final Commands _commands;

  /// The last page asked for did not come. Scrolling asks for it again.
  bool _pageFailed = false;
  late final StreamSubscription<String> _pageFailures;

  List<PostRow>? _posts;

  /// How many screens showed this conversation with this one. A link can open
  /// another over it, at an older message.
  late final int _level;
  bool _covered = false;

  /// Takes what there is to show now, but not while a screen above this one
  /// has the channel elsewhere, nor until its newest messages are back.
  void _look() {
    final id = _isThread ? widget.rootId : widget.channel.id;
    final covered = (_core.screens[id] ?? _level) > _level;
    _covered = covered || _covered && _core.away.contains(id);
    if (!_covered) _posts = _isThread ? _core.threads[id] : _core.channels[id];
  }

  @override
  void initState() {
    super.initState();
    _core = Core.read(context);
    _workspace = _core.workspace;
    _level = _core.screens[_isThread ? widget.rootId : widget.channel.id] ?? 1;
    _core.places.value = [..._core.places.value, _place];
    if (_center != null) WidgetsBinding.instance.addPostFrameCallback((_) => _settle());
    _commands = Commands(_core, widget.channel, widget.rootId, onTaken: _taken)
      ..addListener(() => setState(() {}));
    // Something asked of the server failed. The new text stays, to try again.
    _failures = _core.failures.stream.listen((_) {
      if (_saving) setState(() => _saving = false);
    });
    _pageFailures = _core.notShown.stream.listen((id) => _pageFailed |= id == widget.channel.id);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    Core.of(context);
    final before = _posts;
    _look();
    if (before != null && !identical(before, _posts)) _keepPlace();
    if (_hasBookmarks == null || _center == null) {
      _hasBookmarks =
          !_isThread && (_core.about[widget.channel.id]?.bookmarks.rows.isNotEmpty ?? false);
    }
    final posts = _posts ?? const <PostRow>[];
    _shown |= posts.isNotEmpty;
    _tell(posts);
    if (_editing case final old?) {
      final now = posts.where((post) => post.id == old.id).firstOrNull;
      if (now == null || _saving && now.source != old.source) _stopEditing();
    }
  }

  /// When the last message a screen reader need not say was written. Those that
  /// were here when this opened are read from the list.
  int? _heard;
  String? _toSay;
  Timer? _saying;

  /// Has a screen reader say a new message by someone else. Of many at once it
  /// says the last.
  void _tell(List<PostRow> posts) {
    final onScreen = ModalRoute.isCurrentOf(context) ?? true;
    if (!_isThread && _core.away.contains(widget.channel.id)) return;
    if (_posts == null) return;
    final post = posts.where((post) => !post.mine).lastOrNull;
    final heard = _heard;
    if (heard == null) _heard = posts.lastOrNull?.createdAt ?? 0;
    if (heard == null || post == null || post.createdAt <= heard) return;
    _heard = post.createdAt;
    if (!onScreen || !MediaQuery.supportsAnnounceOf(context)) return;
    _toSay = '${post.author}: ${post.source.isEmpty ? 'New message' : post.source}';
    if (_saying?.isActive ?? false) return;
    final view = View.of(context);
    final direction = Directionality.of(context);
    _saying = Timer(
      const Duration(seconds: 1),
      () => SemanticsService.sendAnnouncement(view, _toSay!, direction),
    );
  }

  void _stopEditing() {
    _editing = null;
    _saving = false;
  }

  /// The new text stays in the box until the server has it.
  bool _saveEdit(String text) {
    if (!_isOpen) return false;
    final post = _editing!;
    if (text.trim() == post.source.trim()) {
      setState(_stopEditing);
      return false;
    }
    rust.editMessage(postId: post.id, message: text);
    setState(() => _saving = true);
    return false;
  }

  /// The server ran the command in the box.
  void _taken(String line, String goto) {
    if (!_isOpen) return;
    if (_composer.currentState?.clear(line) ?? false) {
      _core.saveDraft(widget.channel.id, widget.rootId, '');
    }
    unawaited(_toNewest());
    if (goto.isNotEmpty && (ModalRoute.isCurrentOf(context) ?? false)) {
      unawaited(followLink(context, goto, disguise: null));
    }
  }

  void _post(String message) {
    rust.sendMessage(
      channelId: widget.channel.id,
      rootId: widget.rootId,
      message: message,
      fileIds: _core.takeAttached(widget.channel.id, widget.rootId),
    );
    _core.saveDraft(widget.channel.id, widget.rootId, '');
    unawaited(_toNewest());
  }

  Future<void> _delete(PostRow post) async {
    final sure = await confirm(
      context,
      title: 'Delete message?',
      text: switch (post) {
        PostRow(failed: _?) || PostRow(sending: true) => 'It was not sent.',
        PostRow(:final replies) when replies > 0 => 'Its replies are deleted too, for everyone.',
        _ => 'It is deleted for everyone.',
      },
      action: 'Delete',
    );
    if (!sure) return;
    await rust.deleteMessage(postId: post.id);
    // The whole thread goes with its first message.
    if (mounted && post.id == widget.rootId) Navigator.pop(context);
  }

  @override
  void dispose() {
    _failures.cancel();
    _pageFailures.cancel();
    _saying?.cancel();
    _commands.dispose();
    _core.places.value = [..._core.places.value]..remove(_place);
    _close(_core, widget.channel, widget.rootId);
    super.dispose();
  }

  RenderViewportBase? _view() {
    RenderViewportBase? found;
    void visit(RenderObject child) =>
        child is RenderViewportBase ? found ??= child : child.visitChildren(visit);
    _list.currentContext?.findRenderObject()?.visitChildren(visit);
    return found;
  }

  /// Keeps what the user reads where it is, now that there are other messages.
  void _keepPlace() {
    final posts = _posts ?? const [];
    if (posts.any((post) => post.id == _center)) return;
    final view = _view();
    if (view == null) return;
    final pixels = view.offset.pixels;
    if (_center == null && !_away && pixels < 1) return;
    final rows = _rows();
    final indexes = {for (final (at, post) in posts.indexed) post.id: posts.length - 1 - at};
    // The lowest one with its lower edge on screen, or the one that fills it.
    double bottom(RenderBox row) =>
        view.size.height - row.localToGlobal(Offset(0, row.size.height), ancestor: view).dy;
    final left = [
      for (final row in rows)
        if (indexes.containsKey(row.id)) (row, bottom(row.box)),
    ]..sort((a, b) => a.$2.compareTo(b.$2));
    final (row, up) =
        left.where((row) => row.$2 >= 0).firstOrNull ?? left.lastOrNull ?? (null, 0.0);
    if (_center == null && !_away) {
      if (row == null) return;
      // The list only knows where a row went when it had one there before.
      if (rows.any((other) => other.index == indexes[row.id])) {
        _kept = (row.id, row.inList - pixels);
        WidgetsBinding.instance.addPostFrameCallback((_) => _kept = null);
        return;
      }
    }
    _center = row?.id ?? (_away ? posts.lastOrNull?.id : null);
    _anchor = (up / view.size.height).clamp(0, 1);
    // A list of its own, as places are counted from the message in the middle.
    _older = GlobalKey();
    _newer = GlobalKey();
  }

  /// Where the list has to be for the message in [_kept] to stay.
  double? _keptPlace() {
    final (id, above) = _kept ?? ('', 0);
    if (id.isEmpty) return null;
    final row = _rows().where((row) => row.id == id).firstOrNull;
    return row == null ? null : row.inList - above;
  }

  /// The rows there are now, and how far up its list each one is.
  List<({String id, int index, double inList, RenderBox box})> _rows() {
    final rows = <({String id, int index, double inList, RenderBox box})>[];
    void visit(Element element) {
      if (element.widget.key case ValueKey<String>(value: final id)) {
        final box = element.renderObject! as RenderBox;
        RenderObject? child = box;
        while (child != null && child.parentData is! SliverMultiBoxAdaptorParentData) {
          child = child.parent;
        }
        if (child?.parentData case SliverMultiBoxAdaptorParentData(
          :final index?,
          layoutOffset: final inList?,
          keptAlive: false,
        )) {
          rows.add((id: id, index: index, inList: inList, box: box));
        }
      } else {
        element.visitChildren(visit);
      }
    }

    (_list.currentContext as Element?)?.visitChildren(visit);
    return rows;
  }

  /// Moves the message in the middle up or down when there is not enough on one
  /// side of it to fill the screen. Runs before the screen slides in.
  void _settle() {
    if (!mounted) return;
    final newer = _newer.currentContext?.findRenderObject() as RenderSliver?;
    final older = _older.currentContext?.findRenderObject() as RenderSliver?;
    if (newer?.geometry == null || older?.geometry == null) return;
    final height = older!.constraints.viewportMainAxisExtent;
    final below = newer!.geometry!.scrollExtent / height;
    final above = older.geometry!.scrollExtent / height;
    setState(() {
      if (below < _anchor && !_away) {
        _center = null;
      } else if (above < 1 - _anchor) {
        _anchor = 1 - above;
      }
    });
  }

  Future<void> _toNewest() async {
    if (_away) {
      rust.showNewest(channelId: widget.channel.id);
      await _core.until(() => !_away, const Duration(seconds: 1));
    }
    if (!mounted || _center == null && (_view()?.offset.pixels ?? 0) < 1) return;
    setState(() {
      _center = null;
      _older = GlobalKey();
    });
  }

  void _loadNewer(PostRow newest) {
    if (_covered || _askedAfter == newest.id || !_away) return;
    _askedAfter = newest.id;
    rust.loadNewer(channelId: widget.channel.id);
  }

  void _loadOlder(PostRow oldest) {
    if (_isThread || _askedBefore == oldest.id) return;
    _askedBefore = oldest.id;
    rust.loadOlder(channelId: widget.channel.id);
  }

  /// Not when the list only comes to rest, so that it never asks on its own.
  bool _onScroll(ScrollStartNotification start) {
    if (_pageFailed && start.dragDetails != null) {
      setState(() {
        _pageFailed = false;
        _askedBefore = _askedAfter = null;
      });
    }
    return false;
  }

  @override
  Widget build(BuildContext context) {
    final core = Core.of(context);
    final text = TextTheme.of(context);
    final channel = core.latest(widget.channel);
    final about = core.about[channel.id];
    final archived = about?.archived ?? channel.archived;
    final sub =
        core.typingIn(channel.id, widget.rootId) ??
        (_isThread
            ? channel.name
            : archived
            ? 'Archived channel'
            : switch (channel.members) {
                // Always a line, so the name above stays put when the count comes.
                0 =>
                  presenceWord(channel.presence) ??
                      switch (channel.kind) {
                        .public => 'Public channel',
                        .private => 'Private channel',
                        .group => 'Group message',
                        .direct => 'Direct message',
                      },
                1 => '1 member',
                final members => '$members members',
              });
    final posts = _posts ?? const <PostRow>[];
    final deleted = _isThread && _shown && posts.isEmpty;
    final center = _center == null ? -1 : posts.indexWhere((post) => post.id == _center);
    return Scaffold(
      appBar: AppBar(
        titleSpacing: 0,
        title: Column(
          crossAxisAlignment: .start,
          children: [
            Text(
              _isThread ? 'Thread' : widget.channel.name,
              overflow: .ellipsis,
              style: text.titleMedium,
            ),
            Text(
              sub,
              overflow: .ellipsis,
              style: text.bodySmall!.copyWith(color: ColorScheme.of(context).onSurfaceVariant),
            ),
          ],
        ),
        actions: [
          if (!_isThread)
            IconButton(
              tooltip: 'Channel details',
              onPressed: () => Navigator.push(
                context,
                MaterialPageRoute<void>(builder: (_) => ChannelDetails(channel)),
              ),
              icon: const Icon(LucideIcons.info, size: 22),
            )
          else if (posts.length > 1 && (core.me?.display.threads ?? true))
            TextButton(
              onPressed: () =>
                  rust.followThread(rootId: widget.rootId, follow: !posts.first.following),
              child: Text(posts.first.following ? 'Following' : 'Follow'),
            ),
        ],
        bottom: const BarLine(),
      ),
      body: Column(
        children: [
          if (_hasBookmarks!) BookmarksBar(channel.id),
          Expanded(
            child: Stack(
              fit: .expand,
              children: [
                NotificationListener(
                  key: _list,
                  onNotification: _onScroll,
                  child: deleted
                      ? const EmptyNote('This thread was deleted.')
                      : _posts == null
                      ? core.notLoaded.contains(_isThread ? widget.rootId : channel.id)
                            ? const EmptyNote('This could not be loaded. Go back and try again.')
                            : const Center(child: CircularProgressIndicator.adaptive())
                      : posts.isEmpty
                      ? const EmptyNote('No messages yet.')
                      : center >= 0
                      ? _around(posts, center)
                      : Align(
                          alignment: _isThread ? .topCenter : .bottomCenter,
                          // Reversed, so it opens at the newest message and stays there.
                          child: ListView.builder(
                            key: ObjectKey(_older),
                            reverse: true,
                            shrinkWrap: true,
                            physics: _KeepsPlace(
                              _keptPlace,
                              parent: const AlwaysScrollableScrollPhysics(),
                            ),
                            keyboardDismissBehavior: .onDrag,
                            padding: const .symmetric(vertical: 8),
                            itemCount: posts.length,
                            // A row keeps its state when a newer one moves it up.
                            findChildIndexCallback: (key) {
                              final at = posts.indexWhere((post) => ValueKey(post.id) == key);
                              return at < 0 ? null : posts.length - 1 - at;
                            },
                            itemBuilder: (context, index) {
                              final at = posts.length - 1 - index;
                              return _row(posts, at);
                            },
                          ),
                        ),
                ),
                Align(
                  alignment: .bottomCenter,
                  child: CommandList(
                    _commands.rows,
                    onPick: (line) => _composer.currentState?.write('$line '),
                  ),
                ),
              ],
            ),
          ),
          const OfflineNote(),
          if (archived)
            ArchivedNote(channel)
          else if (!(about?.canPost ?? true))
            const ReadOnlyNote()
          else if (!deleted)
            if (_editing case final editing?)
              Composer(
                key: ValueKey(editing.id),
                draft: editing.source,
                hint: 'Message',
                longest: core.longestMessage,
                onLeave: (_) {},
                onSend: _saveEdit,
                onCancelEdit: () => setState(_stopEditing),
                busy: _saving,
              )
            else
              Composer(
                key: _composer,
                longest: core.longestMessage,
                draft: core.draft(channel.id, widget.rootId)?.text,
                onLeave: (text) {
                  if (_isOpen) core.saveDraft(channel.id, widget.rootId, text);
                },
                onTyping: () => rust.typing(channelId: channel.id, rootId: widget.rootId),
                hint: _isThread ? 'Reply' : 'Message ${widget.channel.name}',
                files: core.attached(channel.id, widget.rootId),
                onAttach: () => attachFiles(context, channel.id, widget.rootId),
                onRetry: (file) => core.upload(channel.id, file),
                onDetach: (file) => core.detach(channel.id, widget.rootId, file),
                onChanged: _commands.typed,
                busy: _commands.running,
                problem: _commands.problem,
                onSend: (text) => _isOpen && _commands.send(context, text, _post),
              ),
        ],
      ),
    );
  }

  /// The messages on both sides of the one it opened at.
  Widget _around(List<PostRow> posts, int center) => Stack(
    alignment: .bottomRight,
    children: [
      NotificationListener<ScrollEndNotification>(
        onNotification: (end) {
          // At the newest, so it keeps to them again. It looks the same.
          if (end.depth == 0 && end.metrics.extentBefore < 1 && !_away) {
            setState(() => _center = null);
          }
          return false;
        },
        child: CustomScrollView(
          key: ObjectKey(_older),
          reverse: true,
          center: _older,
          anchor: _anchor,
          keyboardDismissBehavior: .onDrag,
          slivers: [
            SliverPadding(
              key: _newer,
              padding: const .only(bottom: 8),
              sliver: SliverList.builder(
                itemCount: posts.length - 1 - center,
                itemBuilder: (context, index) {
                  final at = center + 1 + index;
                  return _row(posts, at);
                },
              ),
            ),
            SliverPadding(
              key: _older,
              padding: const .only(top: 8),
              sliver: SliverList.builder(
                itemCount: center + 1,
                itemBuilder: (context, index) {
                  return _row(posts, center - index);
                },
              ),
            ),
          ],
        ),
      ),
      if (_away || widget.showing.isNotEmpty)
        Padding(
          padding: const .all(8),
          child: IconButton.outlined(
            tooltip: 'Newest messages',
            onPressed: _toNewest,
            style: IconButton.styleFrom(
              backgroundColor: ColorScheme.of(context).surface,
              foregroundColor: ColorScheme.of(context).primary,
              side: BorderSide(color: ColorScheme.of(context).outlineVariant),
              fixedSize: const Size.square(44),
            ),
            icon: const Icon(LucideIcons.arrowDown, size: 20),
          ),
        ),
    ],
  );

  /// A message under whatever line belongs above it.
  Widget _row(List<PostRow> posts, int at) {
    if (at == 0) _loadOlder(posts.first);
    if (at == posts.length - 1) _loadNewer(posts.last);
    final post = posts[at];
    final moment = Moment(post.createdAt);
    final newDay = at == 0 || !moment.sameDay(Moment(posts[at - 1].createdAt));
    // Whether older replies could not be loaded, when there are any.
    final failed = _isThread && at == 1 ? _core.olderReplies[widget.rootId] : null;
    final message = Message(
      post,
      showsAuthor: !post.continues || newDay || (_isThread && at == 1),
      onOpenThread: _isThread
          ? null
          : () => openConversation(
              context,
              widget.channel,
              rootId: post.rootId.isEmpty ? post.id : post.rootId,
            ),
      onEdit: () => setState(() {
        _stopEditing();
        _editing = post;
      }),
      onDelete: () => _delete(post),
    );
    return Column(
      key: ValueKey(post.id),
      crossAxisAlignment: .stretch,
      children: [
        if (_isThread && at == 1) ...[
          LabeledLine(switch (failed == null
              ? posts.length - 1
              : max(posts.length - 1, posts.first.replies)) {
            1 => '1 reply',
            final replies => '$replies replies',
          }),
          if (failed != null)
            MoreRow(
              failed: failed,
              onMore: () => rust.loadOlderReplies(rootId: widget.rootId),
            ),
        ] else if (newDay)
          LabeledLine(moment.day(context)),
        if (post.firstUnread) LabeledLine('New messages', color: ColorScheme.of(context).error),
        if (post.id == _lit)
          // Points out the message it opened at, for a moment.
          TweenAnimationBuilder(
            tween: Tween<double>(begin: .14, end: 0),
            duration: const Duration(seconds: 3),
            curve: const Interval(.5, 1),
            onEnd: () => setState(() => _lit = ''),
            builder: (context, alpha, child) => ColoredBox(
              color: ColorScheme.of(context).primary.withValues(alpha: alpha),
              child: child,
            ),
            child: message,
          )
        else
          message,
      ],
    );
  }
}

/// Scrolls to where [_place] says when what is in the list changed, before
/// anyone sees it.
class const _KeepsPlace(final double? Function() _place, {super.parent}) extends ScrollPhysics {
  @override
  _KeepsPlace applyTo(ScrollPhysics? ancestor) =>
      _KeepsPlace(_place, parent: buildParent(ancestor));

  @override
  double adjustPositionForNewDimensions({
    required ScrollMetrics oldPosition,
    required ScrollMetrics newPosition,
    required bool isScrolling,
    required double velocity,
  }) =>
      _place()?.clamp(newPosition.minScrollExtent, newPosition.maxScrollExtent) ??
      super.adjustPositionForNewDimensions(
        oldPosition: oldPosition,
        newPosition: newPosition,
        isScrolling: isScrolling,
        velocity: velocity,
      );
}

/// In place of the box to write in, where the user may not write.
class const ReadOnlyNote({super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => const _NoWriting([
    EmptyNote(
      'This channel is read-only. Only members with permission can post here.',
      padding: .all(16),
    ),
  ]);
}

/// In place of the box to write in, in an archived channel.
class const ArchivedNote(final ChannelRow channel, {super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => _NoWriting([
    const EmptyNote("This channel is archived. New messages can't be posted.", padding: .all(16)),
    if (Core.of(context).about[channel.id]?.canUnarchive ?? false)
      Padding(
        padding: const .only(bottom: 8),
        child: TextButton(
          onPressed: () => rust.unarchiveChannel(channelId: channel.id),
          child: const Text('Unarchive'),
        ),
      ),
  ]);
}

class const _NoWriting(final List<Widget> children) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Container(
    width: double.infinity,
    decoration: BoxDecoration(border: Border(top: Divider.createBorderSide(context))),
    child: SafeArea(
      top: false,
      child: Column(mainAxisSize: .min, children: children),
    ),
  );
}

/// The box a message is written in.
class const Composer({
  super.key,
  required final String hint,

  /// What was written here before and not sent.
  required final String? draft,

  /// Told what is written when the screen closes or the app is left.
  required final ValueChanged<String> onLeave,

  /// Told with every change the user makes.
  final VoidCallback? onTyping,

  /// Told what is in the box with every change, and null when the user leaves
  /// the box.
  final ValueChanged<String?>? onChanged,

  /// Whether the box empties, as what was in it is on its way.
  required final bool Function(String text) onSend,

  /// Why the server refused what is written.
  final String? problem,

  /// What goes with it, and what to do with each.
  final List<Attachment> files = const [],
  final VoidCallback? onAttach,
  final ValueChanged<Attachment>? onRetry,
  final ValueChanged<Attachment>? onDetach,

  /// Set while it changes a message that was sent already.
  final VoidCallback? onCancelEdit,

  /// What was written is on its way.
  final bool busy = false,

  /// The most characters the server takes.
  required final int longest,
}) extends StatefulWidget {
  @override
  State<Composer> createState() => _ComposerState();
}

/// How long a message is, once it is close to all that the server takes.
class const _Counter({required final int length, required final int longest})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    if (length < longest * 9 ~/ 10) return const SizedBox.shrink();
    final colors = ColorScheme.of(context);
    final over = length > longest;
    return Align(
      alignment: .centerRight,
      child: Padding(
        padding: const .only(right: 10, bottom: 4),
        child: Semantics(
          liveRegion: over,
          child: Text(
            over ? '${length - longest} characters too long' : '$length of $longest characters',
            style: TextTheme.of(context).bodySmall!
                .copyWith(color: over ? colors.error : colors.onSurfaceVariant),
          ),
        ),
      ),
    );
  }
}

class _ComposerState extends State<Composer> {
  late final TextEditingController _text = TextEditingController(text: widget.draft)
    ..addListener(() => widget.onChanged?.call(_text.text));

  /// The phone may close an app that is not on screen.
  late final AppLifecycleListener _app;
  late final StreamSubscription<void> _leaving;

  @override
  void initState() {
    super.initState();
    _app = AppLifecycleListener(onHide: () => widget.onLeave(_text.text));
    _leaving = Core.read(context).leaving.stream.listen((_) => widget.onLeave(_text.text));
  }

  @override
  void dispose() {
    _app.dispose();
    _leaving.cancel();
    widget.onLeave(_text.text);
    _text.dispose();
    super.dispose();
  }

  void _send() {
    if (widget.onSend(_text.text)) _text.clear();
  }

  void write(String text) => _text.value = TextEditingValue(
    text: text,
    selection: .collapsed(offset: text.length),
  );

  /// Empties the box, if [line] is still all there is in it.
  bool clear(String line) {
    if (_text.text.trim() != line) return false;
    _text.clear();
    return true;
  }

  /// Something is written or attached, the server takes that much, and all that
  /// is attached is there.
  bool _ready(String text) =>
      (text.trim().isNotEmpty || widget.files.isNotEmpty) &&
      _length(text) <= widget.longest &&
      widget.files.every((file) => file.state is Transfer_Done);

  /// As the server counts, for which an emoji is one.
  int _length(String text) => text.trim().runes.length;

  @override
  Widget build(BuildContext context) => DecoratedBox(
    decoration: BoxDecoration(
      border: Border(top: BorderSide(color: ColorScheme.of(context).outlineVariant)),
    ),
    child: SafeArea(
      top: false,
      child: Padding(
        padding: .fromLTRB(widget.onAttach == null ? 16 : 6, 8, 6, 8),
        child: Column(
          children: [
            if (widget.files.isNotEmpty)
              AttachedFiles(widget.files, onRetry: widget.onRetry!, onDetach: widget.onDetach!),
            if (widget.onCancelEdit case final cancel?)
              Row(
                children: [
                  Expanded(child: Text('Edit message', style: TextTheme.of(context).labelLarge)),
                  IconButton(
                    tooltip: 'Cancel',
                    onPressed: cancel,
                    icon: Icon(
                      LucideIcons.x,
                      size: 20,
                      color: ColorScheme.of(context).onSurfaceVariant,
                    ),
                  ),
                ],
              ),
            ValueListenableBuilder(
              valueListenable: _text,
              builder: (context, value, _) =>
                  _Counter(length: _length(value.text), longest: widget.longest),
            ),
            if (widget.problem case final problem?)
              Container(
                padding: const .fromLTRB(10, 2, 10, 8),
                // The server can say a lot, and the box has to stay on screen.
                constraints: const BoxConstraints(maxHeight: 96),
                child: Align(
                  alignment: .centerLeft,
                  heightFactor: 1,
                  child: SingleChildScrollView(child: Problem(problem)),
                ),
              ),
            Row(
              crossAxisAlignment: .end,
              children: [
                if (widget.onAttach case final attach?)
                  IconButton(
                    tooltip: 'Attach',
                    onPressed: attach,
                    icon: const Icon(LucideIcons.plus),
                  ),
                Expanded(
                  child: Focus(
                    canRequestFocus: false,
                    skipTraversal: true,
                    onFocusChange: (inside) => widget.onChanged?.call(inside ? _text.text : null),
                    child: TextField(
                      controller: _text,
                      onChanged: (text) {
                        if (text.isNotEmpty) widget.onTyping?.call();
                      },
                      minLines: 1,
                      maxLines: 6,
                      autofocus: widget.onCancelEdit != null,
                      // Only while a changed message is saved: this closes the keyboard.
                      readOnly: widget.busy && widget.onCancelEdit != null,
                      textCapitalization: .sentences,
                      enableInlinePrediction: true,
                      decoration: InputDecoration(hintText: widget.hint),
                    ),
                  ),
                ),
                ValueListenableBuilder(
                  valueListenable: _text,
                  builder: (context, value, _) => IconButton(
                    tooltip: widget.onCancelEdit == null ? 'Send' : 'Save',
                    onPressed: widget.busy || !_ready(value.text) ? null : _send,
                    icon: widget.busy
                        ? const SizedBox.square(
                            dimension: 20,
                            child: CircularProgressIndicator.adaptive(semanticsLabel: 'Sending'),
                          )
                        : Icon(
                            widget.onCancelEdit == null ? LucideIcons.arrowUp : LucideIcons.check,
                          ),
                  ),
                ),
              ],
            ),
          ],
        ),
      ),
    ),
  );
}
