import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'core.dart';
import 'dates.dart';
import 'lists.dart';
import 'message.dart';
import 'parts.dart';
import 'src/rust/api/actions.dart' as rust;
import 'src/rust/api/rows.dart';

/// Opens a channel, or the thread [rootId] starts.
void openConversation(BuildContext context, ChannelRow channel, {String rootId = ''}) =>
    Navigator.push(
      context,
      MaterialPageRoute<void>(
        builder: (_) => Conversation(channel: channel, rootId: rootId),
      ),
    );

/// A channel's messages, or one thread's when [rootId] names its first
/// message, with the box to write another.
class const Conversation({super.key, required final ChannelRow channel, final String rootId = ''})
    extends StatefulWidget {
  @override
  State<Conversation> createState() => _ConversationState();
}

class _ConversationState extends State<Conversation> {
  /// The oldest message when older ones were last asked for.
  String? _askedBefore;

  bool get _isThread => widget.rootId.isNotEmpty;

  @override
  void initState() {
    super.initState();
    _isThread
        ? rust.openThread(rootId: widget.rootId)
        : rust.openChannel(channelId: widget.channel.id);
  }

  @override
  void dispose() {
    _isThread
        ? rust.closeThread(rootId: widget.rootId)
        : rust.closeChannel(channelId: widget.channel.id);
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
            0 => presenceWord(channel.presence),
            1 => '1 member',
            final members => '$members members',
          };
    final posts =
        (_isThread ? core.threads[widget.rootId] : core.channels[widget.channel.id]) ?? const [];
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
            if (sub != null)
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
              style: TextButton.styleFrom(
                minimumSize: const .new(44, 44),
                padding: const .symmetric(horizontal: 10),
                tapTargetSize: .shrinkWrap,
                textStyle: text.bodyLarge!.copyWith(fontWeight: .w500),
              ),
              child: Text(posts.first.following ? 'Following' : 'Follow'),
            ),
        ],
        bottom: const BarLine(),
      ),
      body: Column(
        children: [
          Expanded(
            child: Align(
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
          Composer(
            draft: core.drafts
                .where((d) => d.channel.id == channel.id && d.rootId == widget.rootId)
                .firstOrNull
                ?.text,
            onLeave: (text) =>
                rust.saveDraft(channelId: widget.channel.id, rootId: widget.rootId, text: text),
            hint: _isThread ? 'Reply' : 'Message ${widget.channel.name}',
            onSend: (message) => rust.sendMessage(
              channelId: widget.channel.id,
              rootId: widget.rootId,
              message: message,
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
    _text.clear();
  }

  @override
  Widget build(BuildContext context) => DecoratedBox(
    decoration: BoxDecoration(
      border: Border(top: BorderSide(color: ColorScheme.of(context).outlineVariant)),
    ),
    child: SafeArea(
      top: false,
      child: Padding(
        padding: const .fromLTRB(16, 8, 6, 8),
        child: Row(
          crossAxisAlignment: .end,
          children: [
            Expanded(
              child: TextField(
                controller: _text,
                minLines: 1,
                maxLines: 6,
                textCapitalization: .sentences,
                enableInlinePrediction: true,
                decoration: InputDecoration(hintText: widget.hint),
              ),
            ),
            ValueListenableBuilder(
              valueListenable: _text,
              builder: (context, value, _) => IconButton(
                tooltip: 'Send',
                onPressed: value.text.trim().isEmpty ? null : _send,
                icon: const Icon(LucideIcons.arrowUp),
              ),
            ),
          ],
        ),
      ),
    ),
  );
}
