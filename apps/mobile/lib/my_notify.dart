import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'channel_notify.dart';
import 'core.dart';
import 'form.dart';
import 'parts.dart';
import 'src/rust/api/rows.dart';
import 'src/rust/api/you.dart' as rust;

/// What notifies the user, everywhere but where a channel says otherwise.
class const MyNotifyScreen({super.key}) extends StatefulWidget {
  @override
  State<MyNotifyScreen> createState() => _MyNotifyScreenState();
}

class _MyNotifyScreenState extends State<MyNotifyScreen> {
  final _word = TextEditingController();

  @override
  void dispose() {
    _word.dispose();
    super.dispose();
  }

  void _add() {
    if (_word.text.trim().isEmpty) return;
    rust.changeMyNotify(change: .addKeywords(_word.text));
    _word.clear();
  }

  @override
  Widget build(BuildContext context) {
    final me = Core.of(context).me!;
    final notify = me.notify;
    return Scaffold(
      appBar: AppBar(titleSpacing: 0, title: const Text('Notifications'), bottom: const BarLine()),
      body: ListView(
        keyboardDismissBehavior: .onDrag,
        padding: const .only(bottom: 16),
        children: [
          if (notify.toPhones) ...[
            const _Heading('On my phone'),
            Kept(
              value: notify.level,
              onChanged: (level) => rust.changeMyNotify(change: .level(level)),
              builder: (level, change) => SettingRow(
                LucideIcons.bell,
                'Notify me about',
                value: notifyName(level),
                onTap: () async {
                  final picked = await pickOne(
                    context,
                    title: 'Notify me about',
                    choices: [for (final level in NotifyLevel.values) (level, notifyName(level))],
                    chosen: level,
                  );
                  if (picked != null) change(picked);
                },
              ),
            ),
            Kept(
              value: notify.when,
              onChanged: (when) => rust.changeMyNotify(change: .when(when)),
              builder: (when, change) => SettingRow(
                LucideIcons.clock,
                'When to notify me',
                value: _whenName(when),
                onTap: () async {
                  final picked = await pickOne(
                    context,
                    title: 'When to notify me',
                    choices: [for (final when in NotifyWhen.values) (when, _whenName(when))],
                    chosen: when,
                  );
                  if (picked != null) change(picked);
                },
              ),
            ),
            Setting(
              icon: LucideIcons.messagesSquare,
              title: 'Replies in threads I follow',
              about: 'Every reply, not only mentions.',
              value: notify.replies,
              onChanged: (on) => rust.changeMyNotify(change: .replies(on)),
            ),
          ] else
            const Padding(
              padding: .all(16),
              child: Note('Your server does not send notifications to phones.'),
            ),
          const Divider(),
          const _Heading('What counts as a mention'),
          if (me.profile.firstName case final name when name.isNotEmpty)
            Setting(
              title: 'My first name',
              about: '“$name” in a message.',
              value: notify.firstName,
              onChanged: (on) => rust.changeMyNotify(change: .firstName(on)),
            ),
          Setting(
            title: '@channel, @here and @all',
            about: 'Messages to everyone in a channel.',
            value: notify.everyone,
            onChanged: (on) => rust.changeMyNotify(change: .everyone(on)),
          ),
          const Divider(),
          const _Heading('Keywords'),
          Padding(
            padding: const .symmetric(horizontal: 16),
            child: Note('These words count as a mention too. @${me.username} always does.'),
          ),
          for (final word in notify.keywords)
            ListTile(
              minTileHeight: 52,
              contentPadding: const .only(left: 16, right: 4),
              title: Text(word),
              trailing: IconButton(
                tooltip: 'Remove $word',
                onPressed: () => rust.changeMyNotify(change: .removeKeyword(word)),
                icon: const Icon(LucideIcons.x, size: 20),
              ),
            ),
          Padding(
            padding: const .fromLTRB(16, 12, 16, 0),
            child: LabeledField(
              label: 'Add a keyword',
              controller: _word,
              action: .done,
              onSubmitted: _add,
              end: IconButton(
                tooltip: 'Add keyword',
                onPressed: _add,
                icon: const Icon(LucideIcons.plus, size: 20),
              ),
            ),
          ),
        ],
      ),
    );
  }
}

String _whenName(NotifyWhen when) => switch (when) {
  .always => 'Always',
  .away => 'When away or offline',
  .offline => 'Only when offline',
};

class const _Heading(final String text) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Padding(
    padding: const .fromLTRB(16, 16, 16, 4),
    child: Semantics(
      header: true,
      child: Text(
        text,
        style: TextTheme.of(context).labelLarge!
            .copyWith(color: ColorScheme.of(context).onSurfaceVariant),
      ),
    ),
  );
}
