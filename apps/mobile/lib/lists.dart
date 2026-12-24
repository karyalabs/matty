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

/// Opens the messages the user saved, once they are there or it takes too long.
Future<void> openSaved(BuildContext context) async {
  final core = Core.read(context);
  unawaited(rust.loadSaved());
  await core.until(() => core.saved != null, const Duration(milliseconds: 400));
  if (!context.mounted) return;
  await Navigator.push(context, MaterialPageRoute<void>(builder: (_) => const SavedScreen()));
}

/// Messages the user saved. [openSaved] opens it.
class const SavedScreen({super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(titleSpacing: 0, title: const Text('Saved'), bottom: const BarLine()),
    body: switch (Core.of(context).saved) {
      null => const Center(child: CircularProgressIndicator.adaptive()),
      [] => const EmptyNote('Hold a message and choose Save to find it here later.'),
      final rows => ListView.separated(
        itemCount: rows.length,
        separatorBuilder: (_, _) => const Divider(),
        itemBuilder: (context, index) => ActivityTile(rows[index]),
      ),
    },
  );
}

/// Finds messages in the team and the user's direct ones.
class const SearchScreen(final String terms, {super.key}) extends StatefulWidget {
  @override
  State<SearchScreen> createState() => _SearchScreenState();
}

class _SearchScreenState extends State<SearchScreen> {
  late String _terms = widget.terms;

  /// The next page to ask for, and how many rows there were when it was.
  int _page = 0;
  int _askedAt = -1;

  @override
  void initState() {
    super.initState();
    _search(_terms);
  }

  void _search(String terms) {
    if (terms.isEmpty) return;
    _terms = terms;
    _page = 0;
    _askedAt = -1;
    _ask();
  }

  void _ask() =>
      rust.search(terms: _terms, page: _page++, utcOffset: DateTime.now().timeZoneOffset.inSeconds);

  void _more(int rows) {
    if (_askedAt == rows) return;
    _askedAt = rows;
    _ask();
  }

  @override
  Widget build(BuildContext context) {
    final found = Core.of(context).found;
    return Scaffold(
      appBar: AppBar(titleSpacing: 0, title: const Text('Search messages')),
      body: Column(
        children: [
          SearchBox(
            'Search messages',
            initial: widget.terms,
            onSearch: (terms) => setState(() => _search(terms)),
          ),
          const Divider(),
          Expanded(
            child: switch (found) {
              CoreEvent_Found(:final problem?) => EmptyNote(problem),
              CoreEvent_Found(:final terms, :final rows, :final more) when terms == _terms =>
                rows.isEmpty
                    ? EmptyNote('No message has “$terms” in it.')
                    : ListView.separated(
                        key: ValueKey(terms),
                        keyboardDismissBehavior: .onDrag,
                        itemCount: rows.length + (more ? 1 : 0),
                        separatorBuilder: (_, _) => const Divider(),
                        itemBuilder: (context, index) {
                          if (index < rows.length) return ActivityTile(rows[index]);
                          _more(rows.length);
                          return const Padding(
                            padding: .all(16),
                            child: Center(child: CircularProgressIndicator.adaptive()),
                          );
                        },
                      ),
              _ => const Center(child: CircularProgressIndicator.adaptive()),
            },
          ),
        ],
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

  void _open(ChannelRow channel) => openConversation(context, channel, replace: true);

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
            onChanged: (text) => setState(() => _filter = text.toLowerCase()),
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
