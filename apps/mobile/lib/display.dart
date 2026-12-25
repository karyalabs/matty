import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'core.dart';
import 'parts.dart';
import 'src/rust/api/rows.dart';
import 'src/rust/api/you.dart' as rust;

/// How names, times, messages and channels show. The server keeps it, so it is
/// the same on the user's other devices.
class const DisplayScreen({super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final core = Core.of(context);
    final display = core.me!.display;
    // Without a connection the server would not hear of a change.
    ValueChanged<T>? change<T>(DisplayChange Function(T) to) =>
        core.online ? (value) => rust.changeDisplay(change: to(value)) : null;
    return Scaffold(
      appBar: AppBar(titleSpacing: 0, title: const Text('Display'), bottom: const BarLine()),
      body: ListView(
        padding: const .only(bottom: 16),
        children: [
          const ListHeading('Names and times'),
          if (display.names case final names?)
            _Choice(
              LucideIcons.userRound,
              'Show names as',
              value: names,
              choices: const [
                (NameStyle.nickname, 'Nickname'),
                (NameStyle.fullName, 'Full name'),
                (NameStyle.username, 'Username'),
              ],
              onChanged: change(DisplayChange.names),
            ),
          _Choice(
            LucideIcons.clock,
            'Clock',
            value: display.clock,
            choices: const [
              (Clock.phone, 'Same as phone'),
              (Clock.hours12, '12-hour'),
              (Clock.hours24, '24-hour'),
            ],
            onChanged: change(DisplayChange.clock),
          ),
          const Divider(),
          const ListHeading('Messages'),
          if (display.mayChooseThreads)
            Setting(
              title: 'Collapsed reply threads',
              about: 'Replies stay in their thread instead of the channel.',
              value: display.threads,
              onChanged: change(DisplayChange.threads),
            ),
          if (display.linkPreviews case final previews?) ...[
            Setting(
              title: 'Website link previews',
              about: 'A card with the title and picture of a linked page.',
              value: previews,
              onChanged: change(DisplayChange.linkPreviews),
            ),
            Setting(
              title: 'Collapse link previews',
              about: 'Previews start closed. A tap opens them.',
              value: display.collapsePreviews,
              // There is nothing to close without previews.
              onChanged: previews ? change(DisplayChange.collapsePreviews) : null,
            ),
          ],
          Setting(
            title: 'Emoticons as emoji',
            about: 'Show :) as 🙂 and <3 as ❤️.',
            value: display.emoticons,
            onChanged: change(DisplayChange.emoticons),
          ),
          Setting(
            title: 'Join and leave messages',
            about: 'When people join or leave a channel. Yours always show.',
            value: display.joins,
            onChanged: change(DisplayChange.joins),
          ),
          const Divider(),
          const ListHeading('Home'),
          Setting(
            title: 'Group unread channels',
            about: 'Unread channels gather at the top.',
            value: display.groupUnreads,
            onChanged: change(DisplayChange.groupUnreads),
          ),
        ],
      ),
    );
  }
}

/// A setting that is one of a few things.
class const _Choice<T>(
  final IconData icon,
  final String label, {
  required final T value,
  required final List<(T, String)> choices,

  /// Null when it cannot be changed now.
  required final ValueChanged<T>? onChanged,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Kept<T>(
    value: value,
    onChanged: (value) => onChanged?.call(value),
    builder: (value, change) => SettingRow(
      icon,
      label,
      value: choices.firstWhere((choice) => choice.$1 == value).$2,
      onTap: onChanged == null
          ? null
          : () async {
              final picked = await pickOne(context, title: label, choices: choices, chosen: value);
              if (picked != null) change(picked);
            },
    ),
  );
}

/// Shows times below it as the user wants them: what they chose for all of
/// Mattermost's apps, or else as the phone is set.
class const ClockChoice({super.key, required final Widget child}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final media = MediaQuery.of(context);
    return MediaQuery(
      data: switch (Core.of(context).me?.display.clock) {
        .hours12 => media.copyWith(alwaysUse24HourFormat: false),
        .hours24 => media.copyWith(alwaysUse24HourFormat: true),
        .phone || null => media,
      },
      child: child,
    );
  }
}
