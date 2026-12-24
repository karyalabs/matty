import 'dart:async';

import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'core.dart';
import 'dates.dart';
import 'files.dart';
import 'lists.dart';
import 'message.dart';
import 'parts.dart';
import 'src/rust/api/actions.dart' as rust;
import 'src/rust/api/rows.dart';
import 'transitions.dart';

bool _opening = false;

/// Opens a channel, or the thread [rootId] starts. Its messages come from the
/// phone in a few milliseconds, so it waits for them: the screen slides in
/// whole and nothing on it moves afterwards. What the phone does not have
/// shows up when it arrives.
Future<void> openConversation(
  BuildContext context,
  ChannelRow channel, {
  String rootId = '',
  bool replace = false,
}) async {
  if (_opening) return;
  _opening = true;
  final core = Core.read(context);
  final isThread = rootId.isNotEmpty;
  List<PostRow>? posts() => isThread ? core.threads[rootId] : core.channels[channel.id];
  try {
    unawaited(isThread ? rust.openThread(rootId: rootId) : rust.openChannel(channelId: channel.id));
    await core.until(() => posts() != null, const Duration(milliseconds: 250));
    // The pictures on its first screen, so none of them blinks.
    final first = (posts() ?? const <PostRow>[]).reversed.take(12).toList();
    final files = [for (final post in first) ...post.images];
    bool loaded() =>
        first.every((post) => core.avatars.containsKey(post.userId)) &&
        files.map(core.image).every((bytes) => bytes != null);
    await core.until(loaded, const Duration(milliseconds: 100));
    if (context.mounted) {
      await Future.wait([
        for (final bytes in [
          ...{for (final post in first) core.avatars[post.userId]},
          ...files.map(core.image),
        ])
          if (bytes != null) precacheImage(MemoryImage(bytes), context, onError: (_, _) {}),
      ]).timeout(const Duration(milliseconds: 100), onTimeout: () => const []);
    }
  } finally {
    _opening = false;
  }
  if (!context.mounted) return _close(core, channel, rootId);
  final route = BuiltFirstRoute(
    builder: (_) => Conversation(channel: channel, rootId: rootId),
  );
  unawaited(replace ? Navigator.pushReplacement(context, route) : Navigator.push(context, route));
}

/// Forgets the messages here too, so that it opens next on what it has then.
void _close(MattyCore core, ChannelRow channel, String rootId) {
  if (rootId.isEmpty) {
    core.channels.remove(channel.id);
    rust.closeChannel(channelId: channel.id);
  } else {
    core.threads.remove(rootId);
    rust.closeThread(rootId: rootId);
  }
}

/// A channel's messages, or one thread's when [rootId] names its first
/// message, with the box to write another. [openConversation] opens it.
class const Conversation({super.key, required final ChannelRow channel, final String rootId = ''})
    extends StatefulWidget {
  @override
  State<Conversation> createState() => _ConversationState();
}

class _ConversationState extends State<Conversation> {
  /// The oldest message when older ones were last asked for.
  String? _askedBefore;

  bool get _isThread => widget.rootId.isNotEmpty;

  /// The message whose text is being changed, as it was before.
  PostRow? _editing;

  /// The new text is on its way to the server.
  bool _saving = false;

  /// There were messages once. A thread that has none after that was deleted.
  bool _shown = false;

  late final MattyCore _core;
  late final StreamSubscription<String> _failures;

  List<PostRow>? get _posts =>
      _isThread ? _core.threads[widget.rootId] : _core.channels[widget.channel.id];

  @override
  void initState() {
    super.initState();
    _core = Core.read(context);
    // Something asked of the server failed. The new text stays, to try again.
    _failures = _core.failures.stream.listen((_) {
      if (_saving) setState(() => _saving = false);
    });
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    Core.of(context);
    final posts = _posts ?? const [];
    _shown |= posts.isNotEmpty;
    if (_editing case final old?) {
      final now = posts.where((post) => post.id == old.id).firstOrNull;
      if (now == null || _saving && now.source != old.source) _stopEditing();
    }
  }

  void _stopEditing() {
    _editing = null;
    _saving = false;
  }

  void _saveEdit(String text) {
    final post = _editing!;
    if (text.trim() == post.source.trim()) return setState(_stopEditing);
    rust.editMessage(postId: post.id, message: text);
    setState(() => _saving = true);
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
    _close(_core, widget.channel, widget.rootId);
    super.dispose();
  }

  void _loadOlder(PostRow oldest) {
    if (_isThread || _askedBefore == oldest.id) return;
    _askedBefore = oldest.id;
    rust.loadOlder(channelId: widget.channel.id);
  }

  @override
  Widget build(BuildContext context) {
    final core = Core.of(context);
    final text = TextTheme.of(context);
    final channel = core.latest(widget.channel);
    final sub = _isThread
        ? channel.name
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
          };
    final posts = _posts ?? const <PostRow>[];
    final deleted = _isThread && _shown && posts.isEmpty;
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
          else if (posts.length > 1)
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
          Expanded(
            child: deleted
                ? const EmptyNote('This thread was deleted.')
                : Align(
                    alignment: _isThread ? .topCenter : .bottomCenter,
                    // Reversed, so it opens at the newest message and stays there.
                    child: ListView.builder(
                      reverse: true,
                      shrinkWrap: true,
                      keyboardDismissBehavior: .onDrag,
                      padding: const .symmetric(vertical: 8),
                      itemCount: posts.length,
                      itemBuilder: (context, index) {
                        final at = posts.length - 1 - index;
                        if (at == 0) _loadOlder(posts.first);
                        return _row(posts, at);
                      },
                    ),
                  ),
          ),
          const OfflineNote(),
          if (!deleted)
            if (_editing case final editing?)
              Composer(
                key: ValueKey(editing.id),
                draft: editing.source,
                hint: 'Message',
                onLeave: (_) {},
                onSend: _saveEdit,
                onCancelEdit: () => setState(_stopEditing),
                busy: _saving,
              )
            else
              Composer(
                draft: core.drafts
                    .where((d) => d.channel.id == channel.id && d.rootId == widget.rootId)
                    .firstOrNull
                    ?.text,
                onLeave: (text) =>
                    rust.saveDraft(channelId: widget.channel.id, rootId: widget.rootId, text: text),
                hint: _isThread ? 'Reply' : 'Message ${widget.channel.name}',
                files: core.attached(channel.id, widget.rootId),
                onAttach: () => attachFiles(context, channel.id, widget.rootId),
                onRetry: (file) => core.upload(channel.id, file),
                onDetach: (file) => core.detach(channel.id, widget.rootId, file),
                onSend: (message) => rust.sendMessage(
                  channelId: channel.id,
                  rootId: widget.rootId,
                  message: message,
                  fileIds: core.takeAttached(channel.id, widget.rootId),
                ),
              ),
        ],
      ),
    );
  }

  /// A message under whatever line belongs above it.
  Widget _row(List<PostRow> posts, int at) {
    final post = posts[at];
    final moment = Moment(post.createdAt);
    final newDay = at == 0 || !moment.sameDay(Moment(posts[at - 1].createdAt));
    return Column(
      key: ValueKey(post.id),
      crossAxisAlignment: .stretch,
      children: [
        if (_isThread && at == 1)
          LabeledLine(posts.length == 2 ? '1 reply' : '${posts.length - 1} replies')
        else if (newDay)
          LabeledLine(moment.day(context)),
        if (post.firstUnread) LabeledLine('New messages', color: ColorScheme.of(context).error),
        Message(
          post,
          showsAuthor: !post.continues || newDay || (_isThread && at == 1),
          onOpenThread: _isThread
              ? null
              : () => openConversation(context, widget.channel, rootId: post.id),
          onEdit: () => setState(() {
            _stopEditing();
            _editing = post;
          }),
          onDelete: () => _delete(post),
        ),
      ],
    );
  }
}

/// The box a message is written in.
class const Composer({
  super.key,
  required final String hint,

  /// What was written here before and not sent.
  required final String? draft,

  /// Told what is written when the screen closes.
  required final ValueChanged<String> onLeave,
  required final ValueChanged<String> onSend,

  /// What goes with it, and what to do with each.
  final List<Attachment> files = const [],
  final VoidCallback? onAttach,
  final ValueChanged<Attachment>? onRetry,
  final ValueChanged<Attachment>? onDetach,

  /// Set while it changes a message that was sent already.
  final VoidCallback? onCancelEdit,

  /// What was written is on its way.
  final bool busy = false,
}) extends StatefulWidget {
  @override
  State<Composer> createState() => _ComposerState();
}

class _ComposerState extends State<Composer> {
  late final _text = TextEditingController(text: widget.draft);

  @override
  void dispose() {
    if (_text.text != (widget.draft ?? '')) widget.onLeave(_text.text);
    _text.dispose();
    super.dispose();
  }

  void _send() {
    widget.onSend(_text.text);
    // The new text of a message stays until the server has it.
    if (widget.onCancelEdit == null) _text.clear();
  }

  /// Something is written or attached, and all that is attached is there.
  bool _ready(String text) =>
      (text.trim().isNotEmpty || widget.files.isNotEmpty) &&
      widget.files.every((file) => file.state is Transfer_Done);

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
                  child: TextField(
                    controller: _text,
                    minLines: 1,
                    maxLines: 6,
                    autofocus: widget.onCancelEdit != null,
                    readOnly: widget.busy,
                    textCapitalization: .sentences,
                    enableInlinePrediction: true,
                    decoration: InputDecoration(hintText: widget.hint),
                  ),
                ),
                ValueListenableBuilder(
                  valueListenable: _text,
                  builder: (context, value, _) => IconButton(
                    tooltip: widget.onCancelEdit == null ? 'Send' : 'Save',
                    onPressed: widget.busy || !_ready(value.text) ? null : _send,
                    icon: Icon(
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
