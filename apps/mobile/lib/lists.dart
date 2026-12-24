import 'dart:async';

import 'package:material_ui/material_ui.dart';

import 'activity.dart';
import 'channels.dart';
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

/// Opens a channel's pinned messages, once they are there or it takes too long.
Future<void> openPinned(BuildContext context, ChannelRow channel) async {
  final core = Core.read(context);
  core.pinned.remove(channel.id);
  unawaited(rust.loadPinned(channelId: channel.id));
  await core.until(() => core.pinned.containsKey(channel.id), const Duration(milliseconds: 400));
  if (!context.mounted) return;
  await Navigator.push(context, MaterialPageRoute<void>(builder: (_) => PinnedScreen(channel)));
}

/// Messages pinned in a channel. [openPinned] opens it.
class const PinnedScreen(final ChannelRow channel, {super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(titleSpacing: 0, title: const Text('Pinned messages'), bottom: const BarLine()),
    body: switch (Core.of(context).pinned[channel.id]) {
      null => const Center(child: CircularProgressIndicator.adaptive()),
      [] => const EmptyNote(
        'Hold a message and choose Pin to channel to keep it here for everyone.',
      ),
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

/// Opens the direct message with someone, which the server may have to make.
Future<void> messagePerson(BuildContext context, String userId, {bool replace = false}) async {
  final core = Core.read(context);
  var channel = rust.messagePerson(userId: userId);
  if (channel == null) {
    final opened = core.opened.stream.listen((row) {
      if (row.userId == userId) channel = row;
      core.look();
    });
    await core.until(() => channel != null, const Duration(seconds: 10));
    await opened.cancel();
  }
  if (channel case final channel? when context.mounted) {
    await openConversation(context, channel, replace: replace);
  }
}

/// Picks who to write to.
class const NewMessageScreen({super.key}) extends StatefulWidget {
  @override
  State<NewMessageScreen> createState() => _NewMessageScreenState();
}

class _NewMessageScreenState extends State<NewMessageScreen> {
  String _filter = '';

  @override
  void initState() {
    super.initState();
    rust.loadPeople();
  }

  @override
  Widget build(BuildContext context) {
    final people = Core.of(context).people.where((person) => person.matches(_filter)).toList();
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
                      final id = people[index].id;
                      return PersonTile(
                        people[index],
                        onTap: () => messagePerson(context, id, replace: true),
                      );
                    },
                  ),
          ),
        ],
      ),
    );
  }
}
