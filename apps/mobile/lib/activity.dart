import 'package:cupertino_ui/cupertino_ui.dart' show CupertinoSlidingSegmentedControl;
import 'package:material_ui/material_ui.dart';

import 'conversation.dart';
import 'core.dart';
import 'dates.dart';
import 'message.dart';
import 'parts.dart';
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
    final rows = Core.of(context).activity.where(_filter.shows).toList();
    return Scaffold(
      appBar: AppBar(title: Text('Activity', style: text.headlineMedium)),
      body: Column(
        children: [
          Padding(
            padding: const .fromLTRB(16, 0, 16, 6),
            child: _FilterBar(_filter, onChanged: (filter) => setState(() => _filter = filter)),
          ),
          const Divider(),
          Expanded(
            child: rows.isEmpty
                ? EmptyNote(_filter.none)
                : ListView.separated(
                    // Each filter starts at its own top.
                    key: ValueKey(_filter),
                    itemCount: rows.length,
                    separatorBuilder: (_, _) => const Divider(),
                    itemBuilder: (context, index) => ActivityTile(rows[index]),
                  ),
          ),
        ],
      ),
    );
  }
}

/// iOS's own segmented control at its own size, 32 high. The space around it
/// takes taps too, so each choice is still 44 high to a finger.
class const _FilterBar(final _Filter chosen, {required final ValueChanged<_Filter> onChanged})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    final style = TextTheme.of(context).bodySmall!;
    final dark = colors.brightness == .dark;
    return ConstrainedBox(
      constraints: const BoxConstraints(minHeight: 44),
      child: Stack(
        alignment: .center,
        children: [
          Positioned.fill(
            child: Row(
              crossAxisAlignment: .stretch,
              children: [
                for (final filter in _Filter.values)
                  Expanded(
                    child: Semantics(
                      button: true,
                      selected: filter == chosen,
                      label: filter.label,
                      child: GestureDetector(behavior: .opaque, onTap: () => onChanged(filter)),
                    ),
                  ),
              ],
            ),
          ),
          ExcludeSemantics(
            child: SizedBox(
              width: .infinity,
              child: CupertinoSlidingSegmentedControl<_Filter>(
                groupValue: chosen,
                backgroundColor: colors.surfaceContainer,
                thumbColor: dark ? colors.outlineVariant : colors.surface,
                onValueChanged: (filter) => onChanged(filter!),
                children: {
                  for (final filter in _Filter.values)
                    filter: Text(
                      filter.label,
                      maxLines: 1,
                      overflow: .ellipsis,
                      style: style.copyWith(fontWeight: filter == chosen ? .w600 : .w500),
                    ),
                },
              ),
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
      _ => row.channel.name,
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
      hint: row.unread ? 'Unread' : null,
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
              Avatar(userId: row.userId, name: row.author, size: 40),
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
                          child: Text(
                            _what,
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
