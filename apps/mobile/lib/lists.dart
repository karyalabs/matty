import 'dart:async';

import 'package:material_ui/material_ui.dart';

import 'activity.dart';
import 'conversation.dart';
import 'core.dart';
import 'dates.dart';
import 'parts.dart';
import 'src/rust/api/actions.dart' as rust;
import 'src/rust/api/rows.dart';

/// The threads the user follows.
class const ThreadsScreen({super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final rows = Core.of(context).activity.where((row) => row.inThread).toList();
    return Scaffold(
      appBar: AppBar(titleSpacing: 0, title: const Text('Threads'), bottom: const BarLine()),
      body: rows.isEmpty
          ? const EmptyNote('Threads you follow will be listed here.')
          : ListView.separated(
              itemCount: rows.length,
              separatorBuilder: (_, _) => const Divider(),
              itemBuilder: (context, index) => ActivityTile(rows[index]),
            ),
    );
  }
}

/// Messages the user began and has not sent.
class const DraftsScreen({super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final rows = Core.of(context).drafts;
    final text = TextTheme.of(context);
    final quiet = text.bodySmall!.copyWith(color: ColorScheme.of(context).onSurfaceVariant);
    return Scaffold(
      appBar: AppBar(titleSpacing: 0, title: const Text('Drafts'), bottom: const BarLine()),
      body: rows.isEmpty
          ? const EmptyNote('Messages you start and don’t send will be listed here.')
          : ListView.separated(
              itemCount: rows.length,
              separatorBuilder: (_, _) => const Divider(),
              itemBuilder: (context, index) {
                final DraftRow(:channel, :rootId, text: draft, :at) = rows[index];
                return InkWell(
                  onTap: () => openConversation(context, channel, rootId: rootId),
                  child: Padding(
                    padding: const .symmetric(horizontal: 16, vertical: 12),
                    child: Column(
                      crossAxisAlignment: .start,
                      children: [
                        Row(
                          spacing: 8,
                          children: [
                            Expanded(
                              child: Text(
                                rootId.isEmpty ? channel.name : 'Thread in ${channel.name}',
                                overflow: .ellipsis,
                                style: text.labelLarge,
                              ),
                            ),
                            Text(Moment(at).short(context), style: quiet),
                          ],
                        ),
                        Text(draft, maxLines: 3, overflow: .ellipsis, style: text.bodyLarge),
                      ],
                    ),
                  ),
                );
              },
            ),
    );
  }
}

/// Picks who to write to.
class const NewMessageScreen({super.key}) extends StatefulWidget {
  @override
  State<NewMessageScreen> createState() => _NewMessageScreenState();
}

class _NewMessageScreenState extends State<NewMessageScreen> {
  String _filter = '';
  StreamSubscription<ChannelRow>? _opened;

  @override
  void initState() {
    super.initState();
    rust.loadPeople();
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _opened ??= Core.of(context).opened.stream.listen(_open);
  }

  @override
  void dispose() {
    _opened?.cancel();
    super.dispose();
  }

  void _open(ChannelRow channel) => Navigator.pushReplacement(
    context,
    MaterialPageRoute<void>(builder: (_) => Conversation(channel: channel)),
  );

  @override
  Widget build(BuildContext context) {
    final people = Core.of(context).people
        .where((p) => p.name.toLowerCase().contains(_filter) || p.username.contains(_filter))
        .toList();
    return Scaffold(
      appBar: AppBar(titleSpacing: 0, title: const Text('New message')),
      body: Column(
        children: [
          SearchBox(
            'Search people',
            autofocus: true,
            onChanged: (text) => setState(() => _filter = text),
          ),
          Expanded(
            child: people.isEmpty && _filter.isNotEmpty
                ? const EmptyNote('Nobody has that name.')
                : ListView.builder(
                    keyboardDismissBehavior: .onDrag,
                    itemCount: people.length,
                    itemBuilder: (context, index) {
                      final PersonRow(:id, :name, :username, :presence) = people[index];
                      return ListTile(
                        minTileHeight: 60,
                        leading: PresenceAvatar(
                          userId: id,
                          name: name,
                          presence: presence,
                          size: 40,
                        ),
                        title: Text(name, style: TextTheme.of(context).bodyLarge),
                        subtitle: Text('@$username'),
                        onTap: () {
                          if (rust.messagePerson(userId: id) case final channel?) _open(channel);
                        },
                      );
                    },
                  ),
          ),
        ],
      ),
    );
  }
}

/// What a channel is for and who is in it.
class const ChannelDetails(final ChannelRow channel, {super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final row = Core.of(context).latest(channel);
    final text = TextTheme.of(context);
    final quiet = text.bodySmall!.copyWith(color: ColorScheme.of(context).onSurfaceVariant);
    final facts = [
      ('Name', row.name),
      if (row.purpose.isNotEmpty) ('Purpose', row.purpose),
      if (row.members > 0) ('Members', '${row.members}'),
      (
        'Who can join',
        switch (row.kind) {
          .public => 'Anyone in the team',
          .private => 'Only people who are invited',
          .direct || .group => 'Only the people in it',
        },
      ),
      if (row.muted) ('Notifications', 'Muted'),
    ];
    return Scaffold(
      appBar: AppBar(titleSpacing: 0, title: const Text('Details'), bottom: const BarLine()),
      body: ListView(
        padding: const .all(16),
        children: [
          for (final (label, value) in facts)
            Padding(
              padding: const .only(bottom: 16),
              child: Column(
                crossAxisAlignment: .start,
                children: [
                  Text(label, style: quiet),
                  Text(value, style: text.bodyLarge),
                ],
              ),
            ),
        ],
      ),
    );
  }
}
