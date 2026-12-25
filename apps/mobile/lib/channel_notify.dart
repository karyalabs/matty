import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'core.dart';
import 'form.dart';
import 'parts.dart';
import 'src/rust/api/actions.dart' as rust;
import 'src/rust/api/rows.dart';

/// Opens what a channel notifies the user's phones about.
void openChannelNotify(BuildContext context, ChannelRow channel) =>
    Navigator.push(context, MaterialPageRoute<void>(builder: (_) => ChannelNotifyScreen(channel)));

/// Which messages notify, in words.
String notifyName(NotifyLevel level) => switch (level) {
  .all => 'All new messages',
  .mentions => 'Mentions and direct messages',
  .nothing => 'Nothing',
};

/// What a channel notifies the user's phones about.
class const ChannelNotifyScreen(final ChannelRow channel, {super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final core = Core.of(context);
    final row = core.latest(channel);
    final notify = core.about[row.id]?.notify;
    // Without threads, a reply is a message like any other.
    final threads = core.me?.display.threads ?? true;
    final text = TextTheme.of(context);

    /// Changes one thing, unless the channel is muted: then nothing counts.
    ValueChanged<T>? change<T>(NotifyChange Function(T) to) => row.muted || notify == null
        ? null
        : (value) => rust.changeChannelNotify(channelId: row.id, change: to(value));

    return Scaffold(
      appBar: AppBar(titleSpacing: 0, title: const Text('Notifications'), bottom: const BarLine()),
      body: ListView(
        padding: const .symmetric(vertical: 16),
        children: [
          if (row.muted)
            const Padding(
              padding: .fromLTRB(16, 0, 16, 16),
              child: Note('This channel is muted. These settings are off until you unmute it.'),
            ),
          Padding(
            padding: const .fromLTRB(16, 0, 16, 4),
            child: Semantics(
              header: true,
              child: Text(
                'Notify my phone about',
                style: text.labelLarge!.copyWith(color: ColorScheme.of(context).onSurfaceVariant),
              ),
            ),
          ),
          Kept<NotifyLevel?>(
            value: notify?.level,
            onChanged: (level) => change(NotifyChange.level)?.call(level),
            builder: (chosen, choose) => Column(
              children: [
                for (final level in [null, ...NotifyLevel.values])
                  ListTile(
                    minTileHeight: 52,
                    enabled: !row.muted && notify != null,
                    selected: notify != null && level == chosen,
                    title: Text(
                      level == null
                          ? 'My default (${notifyName(notify?.usual ?? .mentions)})'
                          : notifyName(level),
                    ),
                    trailing: notify != null && level == chosen
                        ? const Icon(LucideIcons.check, size: 20)
                        : null,
                    onTap: () => choose(level),
                  ),
              ],
            ),
          ),
          const Divider(),
          Setting(
            title: 'Ignore @channel, @here and @all',
            about: 'They do not count as mentions here.',
            value: notify?.ignoreEveryone ?? false,
            onChanged: change(NotifyChange.ignoreEveryone),
          ),
          if (threads)
            Setting(
              title: 'Follow all new threads',
              about: 'New threads here show in Threads.',
              value: notify?.followThreads ?? false,
              onChanged: change(NotifyChange.followThreads),
            ),
          // Last, so that nothing moves when it comes or goes.
          if (threads && (notify?.level ?? notify?.usual) == .mentions)
            Setting(
              title: 'Replies in threads I follow',
              about: 'Every reply, not only mentions.',
              value: notify!.replies,
              onChanged: change(NotifyChange.replies),
            ),
        ],
      ),
    );
  }
}
