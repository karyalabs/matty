import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'channel_notify.dart';
import 'channels.dart';
import 'core.dart';
import 'form.dart';
import 'parts.dart';
import 'lists.dart';
import 'src/rust/api/choices.dart' as choices;
import 'src/rust/api/rows.dart';
import 'src/rust/api/you.dart' as rust;

/// What notifies the user, everywhere but where a channel says otherwise.
class const MyNotifyScreen({super.key}) extends StatefulWidget {
  @override
  State<MyNotifyScreen> createState() => _MyNotifyScreenState();
}

class _MyNotifyScreenState extends State<MyNotifyScreen> {
  final _word = TextEditingController();

  /// As last known: when the session ends, this is still there to slide away.
  late Me _me;

  @override
  void dispose() {
    _word.dispose();
    super.dispose();
  }

  Future<void> _add() async {
    final typed = _word.text;
    if (typed.trim().isEmpty) return;
    final core = Core.read(context);
    final before = core.me?.notify.keywords;
    unawaited(rust.changeMyNotify(change: .addKeywords(typed)));
    _word.clear();
    final refused = await core.refused(
      () => !mounted || !listEquals(core.me?.notify.keywords, before),
      const Duration(seconds: 30),
    );
    // What the server did not take is there to try again.
    if (refused && mounted && _word.text.isEmpty) _word.text = typed;
  }

  @override
  Widget build(BuildContext context) {
    final me = _me = Core.of(context).me ?? _me;
    final notify = me.notify;
    return Screen(
      appBar: AppBar(titleSpacing: 0, title: const Text('Notifications'), bottom: const BarLine()),
      body: ListView(
        keyboardDismissBehavior: .onDrag,
        padding: const .only(bottom: 16),
        children: [
          if (notify.toPhones) ...[
            const ListHeading('On my phone'),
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
            // Without threads, a reply is a message like any other.
            if (me.display.threads)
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
          const ListHeading('What counts as a mention'),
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
          const ListHeading('Keywords'),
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
          const SizedBox(height: 16),
          const Divider(),
          const ListHeading('Hidden'),
          SettingRow(
            LucideIcons.messageSquareOff,
            'Muted words',
            value: _count(choices.mutedWords().length),
            onTap: () => Navigator.push(
              context,
              MaterialPageRoute<void>(builder: (_) => const MutedWordsScreen()),
            ),
          ),
          SettingRow(
            LucideIcons.eyeOff,
            'Hidden people',
            value: _count(choices.hiddenPeople().length),
            onTap: () => Navigator.push(
              context,
              MaterialPageRoute<void>(builder: (_) => const HiddenPeopleScreen()),
            ),
          ),
        ],
      ),
    );
  }
}

String _count(int count) => count == 0 ? 'None' : '$count';

/// Words that fold the messages that hold them.
class const MutedWordsScreen({super.key}) extends StatefulWidget {
  @override
  State<MutedWordsScreen> createState() => _MutedWordsScreenState();
}

class _MutedWordsScreenState extends State<MutedWordsScreen> with ForAccount {
  final _word = TextEditingController();
  String? _problem;

  @override
  void dispose() {
    _word.dispose();
    super.dispose();
  }

  void _add() {
    if (_word.text.trim().isEmpty || !mayGo('Add it again.')) return;
    final problem = choices.muteWord(account: account, word: _word.text);
    if (problem == null) _word.clear();
    setState(() => _problem = problem);
  }

  @override
  Widget build(BuildContext context) {
    Core.of(context);
    return Screen(
      appBar: AppBar(titleSpacing: 0, title: const Text('Muted words'), bottom: const BarLine()),
      body: ListView(
        keyboardDismissBehavior: .onDrag,
        padding: const .symmetric(vertical: 16),
        children: [
          const Padding(
            padding: .symmetric(horizontal: 16),
            child: Note(
              'Messages with one of these fold to a line with Show. Your own always show. '
              'They can still notify this phone.',
            ),
          ),
          for (final word in choices.mutedWords())
            ListTile(
              minTileHeight: 52,
              contentPadding: const .only(left: 16, right: 4),
              title: Text(word),
              trailing: IconButton(
                tooltip: 'Remove $word',
                onPressed: () => choices.unmuteWord(word: word),
                icon: const Icon(LucideIcons.x, size: 20),
              ),
            ),
          Padding(
            padding: const .fromLTRB(16, 12, 16, 0),
            child: LabeledField(
              label: 'Add a word or phrase',
              controller: _word,
              action: .done,
              problem: _problem,
              onSubmitted: _add,
              end: IconButton(
                tooltip: 'Add word',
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

/// People whose messages fold.
class const HiddenPeopleScreen({super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    Core.of(context);
    final people = choices.hiddenPeople();
    return Screen(
      appBar: AppBar(titleSpacing: 0, title: const Text('Hidden people'), bottom: const BarLine()),
      body: people.isEmpty
          ? const EmptyNote('Nobody is hidden. You can hide someone in their profile.')
          : ListView(
              children: [
                for (final person in people)
                  PersonTile(person, onTap: () => showPerson(context, person)),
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
