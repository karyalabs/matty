import 'package:material_ui/material_ui.dart';

import 'conversation.dart';
import 'core.dart';
import 'dates.dart';
import 'message.dart';
import 'parts.dart';
import 'priority.dart';
import 'src/rust/api/actions.dart' as rust;
import 'src/rust/api/rows.dart';

enum const _Filter(final String label, final String none) {
  all('All', 'Mentions and replies will be listed here.'),
  mentions('Mentions', 'Nobody has mentioned you yet.'),
  threads('Threads', 'Threads you follow will be listed here.');

  bool shows(ActivityRow row) => switch (this) {
    all => true,
    mentions => row.kind == .mention,
    threads => row.inThread,
  };
}

/// Mentions and threads, newest first, with [more] at the end while there are
/// older ones.
class const ActivityList(final List<ActivityRow> rows, {super.key, final MoreRow? more})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ListView.separated(
    itemCount: rows.length + (more == null ? 0 : 1),
    separatorBuilder: (_, _) => const Divider(),
    itemBuilder: (context, index) => index < rows.length ? ActivityTile(rows[index]) : more,
  );
}

/// Asks for older threads, while there are any.
MoreRow? olderThreads(MattyCore core) => core.olderThreads
    ? MoreRow(
        key: ValueKey(core.activity.where((row) => row.inThread).length),
        failed: core.olderThreadsFailed,
        onMore: rust.loadOlderThreads,
      )
    : null;

/// Asks for older mentions, while there are any. Not every message found is
/// listed, so its key is the moment they end.
MoreRow? _olderMentions(MattyCore core) => switch (core.mentionsFrom) {
  null => null,
  final from => MoreRow(
    key: ValueKey(from),
    failed: core.olderMentionsFailed,
    onMore: rust.loadOlderMentions,
  ),
};

/// Asks for both.
MoreRow? _olderOfAll(MattyCore core) => switch (core.allFrom) {
  null => null,
  final from => MoreRow(
    key: ValueKey(from),
    failed: core.olderThreadsFailed || core.olderMentionsFailed,
    onMore: () {
      if (core.olderThreads) rust.loadOlderThreads();
      if (core.mentionsFrom != null) rust.loadOlderMentions();
    },
  ),
};

/// Mentions of the user, and the threads they follow.
class const ActivityTab({super.key}) extends StatefulWidget {
  @override
  State<ActivityTab> createState() => _ActivityTabState();
}

class _ActivityTabState extends State<ActivityTab> {
  _Filter _filter = .all;

  @override
  Widget build(BuildContext context) {
    final text = TextTheme.of(context);
    final core = Core.of(context);
    // There is nothing to narrow without threads.
    final threads = core.me?.display.threads ?? true;
    final filter = threads ? _filter : _Filter.mentions;
    // Until both are loaded further back, a row from before that would have
    // others come above it.
    final from = filter == .all ? core.allFrom ?? 0 : 0;
    final rows = [
      for (final row in core.activity)
        if (filter.shows(row) && row.at >= from) row,
    ];
    final more = switch (filter) {
      .all => _olderOfAll(core),
      .mentions => _olderMentions(core),
      .threads => olderThreads(core),
    };
    return Screen(
      appBar: AppBar(title: Text('Activity', style: text.headlineMedium)),
      body: Column(
        children: [
          if (threads)
            Padding(
              padding: const .fromLTRB(16, 0, 16, 6),
              child: ChoiceBar(
                _filter,
                choices: {for (final filter in _Filter.values) filter: filter.label},
                onChanged: (filter) => setState(() => _filter = filter),
              ),
            ),
          const Divider(),
          Expanded(
            child: rows.isEmpty && more == null
                ? EmptyNote(filter.none)
                : ActivityList(
                    rows,
                    // Each filter starts at its own top.
                    key: ValueKey(filter),
                    more: more,
                  ),
          ),
        ],
      ),
    );
  }
}

class const ActivityTile(final ActivityRow row, {super.key}) extends StatelessWidget {
  String get _what {
    final who = row.mine ? 'You' : row.firstName;
    final where = switch (row.channel.kind) {
      .direct => 'a direct message',
      .group => 'a group message',
      _ => listedName(row.channel),
    };
    return switch (row.kind) {
      .mention => '$who mentioned you in $where',
      .replyToMe when !row.mine => '$who replied to you in $where',
      .replyToMe || .reply => '$who replied in $where',
      .thread => '$who started a thread in $where',
      .message => '${row.mine ? 'You' : row.author} in $where',
    };
  }

  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    final text = TextTheme.of(context);
    final quiet = text.bodySmall!.copyWith(color: colors.onSurfaceVariant);
    return Semantics(
      button: true,
      label: row.unread ? 'Unread' : null,
      child: InkWell(
        onTap: () => openConversation(
          context,
          row.channel,
          rootId: row.rootId,
          showing: switch (row.kind) {
            .message || .mention => row.postId,
            _ => '',
          },
        ),
        child: Padding(
          padding: const .symmetric(horizontal: 16, vertical: 12),
          child: Row(
            crossAxisAlignment: .start,
            spacing: 12,
            children: [
              Avatar(userId: row.userId, name: row.author, webhook: row.webhook, size: 40),
              Expanded(
                child: Column(
                  crossAxisAlignment: .start,
                  children: [
                    Row(
                      crossAxisAlignment: .baseline,
                      textBaseline: .alphabetic,
                      spacing: 8,
                      children: [
                        Expanded(
                          child: Text.rich(
                            TextSpan(
                              children: [
                                if (row.bot) BotTag.span,
                                TextSpan(text: _what),
                              ],
                            ),
                            maxLines: 2,
                            overflow: .ellipsis,
                            style: text.labelLarge!.copyWith(
                              fontWeight: row.unread ? .w600 : .w400,
                              color: row.unread ? null : colors.onSurfaceVariant,
                            ),
                          ),
                        ),
                        // A date with its year takes two lines when text is large.
                        ConstrainedBox(
                          constraints: const BoxConstraints(maxWidth: 120),
                          child: Text(Moment(row.at).short(context), textAlign: .end, style: quiet),
                        ),
                      ],
                    ),
                    if (row.autoReply) const AutoReplyTag(),
                    if (row.priority case SendPriority(:final level, :final ack))
                      PriorityTag(level, ack: ack),
                    if (row.spans.isEmpty)
                      Text('Attachment', style: text.bodyLarge)
                    else
                      DefaultTextStyle.merge(
                        style: text.bodyLarge,
                        child: SpanText(row.spans, maxLines: 3),
                      ),
                  ],
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
