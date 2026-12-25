import 'dart:async';

import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'activity.dart';
import 'channels.dart';
import 'conversation.dart';
import 'core.dart';
import 'dates.dart';
import 'files.dart';
import 'parts.dart';
import 'src/rust/api/actions.dart' as rust;
import 'src/rust/api/rows.dart';

/// The threads the user follows.
class const ThreadsScreen({super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final core = Core.of(context);
    final rows = core.activity.where((row) => row.inThread).toList();
    return Scaffold(
      appBar: AppBar(titleSpacing: 0, title: const Text('Threads'), bottom: const BarLine()),
      body: rows.isEmpty
          ? const EmptyNote('Threads you follow will be listed here.')
          : ActivityList(rows, older: core.olderThreads),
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

/// Opens a channel's files, once they are there or it takes too long.
Future<void> openChannelFiles(BuildContext context, ChannelRow channel) async {
  final core = Core.read(context);
  core.files.remove(channel.id);
  unawaited(rust.loadFiles(channelId: channel.id));
  await core.until(() => core.files.containsKey(channel.id), const Duration(milliseconds: 400));
  if (!context.mounted) return;
  await Navigator.push(context, MaterialPageRoute<void>(builder: (_) => FilesScreen(channel)));
}

/// The newest files in a channel. [openChannelFiles] opens it.
class const FilesScreen(final ChannelRow channel, {super.key}) extends StatefulWidget {
  @override
  State<FilesScreen> createState() => _FilesScreenState();
}

class _FilesScreenState extends State<FilesScreen> {
  String _filter = '';

  @override
  Widget build(BuildContext context) {
    final files = Core.of(context).files[widget.channel.id];
    final shown = [...?files?.where((file) => file.name.toLowerCase().contains(_filter))];
    return Scaffold(
      appBar: AppBar(titleSpacing: 0, title: const Text('Files')),
      body: Column(
        children: [
          SearchBox(
            'Search files',
            onChanged: (text) => setState(() => _filter = text.toLowerCase()),
          ),
          Expanded(
            child: switch (shown) {
              _ when files == null => const Center(child: CircularProgressIndicator.adaptive()),
              [] when _filter.isEmpty => const EmptyNote(
                'Files shared in this channel will be listed here.',
              ),
              [] => const EmptyNote('No file has that name.'),
              _ => FileList(shown),
            },
          ),
        ],
      ),
    );
  }
}

enum const _Find(final String label) {
  messages('Messages'),
  files('Files'),
}

/// Finds messages and files in the team and the user's direct ones.
class const SearchScreen(final String terms, {super.key}) extends StatefulWidget {
  @override
  State<SearchScreen> createState() => _SearchScreenState();
}

class _SearchScreenState extends State<SearchScreen> {
  late final _box = TextEditingController(text: widget.terms);
  final _focus = FocusNode();
  late String _terms = widget.terms;
  _Find _find = .messages;

  /// The next page to ask for, and how many rows there were when it was.
  int _page = 0;
  int _askedAt = -1;

  @override
  void initState() {
    super.initState();
    _search(_terms);
  }

  void _search(String terms) {
    _terms = terms;
    if (terms.isEmpty) return;
    _page = 0;
    _askedAt = -1;
    Core.read(context).rememberSearch(terms);
    _ask();
  }

  /// Puts [text] in the box, and searches for it when it is [whole].
  void _write(String text, {bool whole = false}) {
    _box.value = TextEditingValue(
      text: text,
      selection: .collapsed(offset: text.length),
    );
    if (whole) {
      _focus.unfocus();
      setState(() => _search(text));
    } else {
      _focus.requestFocus();
    }
  }

  @override
  void dispose() {
    _box.dispose();
    _focus.dispose();
    super.dispose();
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
      appBar: AppBar(titleSpacing: 0, title: const Text('Search')),
      body: Column(
        children: [
          SearchBox(
            'Search messages and files',
            controller: _box,
            focusNode: _focus,
            autofocus: widget.terms.isEmpty,
            onChanged: (terms) {
              if (terms.isEmpty && _terms.isNotEmpty) setState(() => _terms = '');
            },
            onSearch: (terms) => setState(() => _search(terms)),
          ),
          if (_terms.isNotEmpty) ...[
            Padding(
              padding: const .fromLTRB(16, 0, 16, 6),
              child: ChoiceBar(
                _find,
                choices: {for (final find in _Find.values) find: find.label},
                onChanged: (find) => setState(() => _find = find),
              ),
            ),
            const Divider(),
          ],
          Expanded(
            child: switch (found) {
              _ when _terms.isEmpty => _SearchHelp(_write),
              CoreEvent_Found(:final problem?) => EmptyNote(problem),
              CoreEvent_Found(:final terms, :final files) when terms == _terms && _find == .files =>
                files.isEmpty
                    ? EmptyNote('No file has “$terms” in it.')
                    : FileList(files, key: ValueKey(terms), withChannel: true),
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

/// What the user searched for before, and what a search can say. [onWrite] puts
/// it in the box.
class const _SearchHelp(final void Function(String text, {bool whole}) onWrite)
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final core = Core.of(context);
    final text = TextTheme.of(context);
    final searches = core.accounts.current?.searches ?? const [];
    final today = DateTime.now().toIso8601String().substring(0, 10);
    return ListView(
      keyboardDismissBehavior: .onDrag,
      padding: const .only(bottom: 16),
      children: [
        if (searches.isNotEmpty) ...[
          ListHeading(
            'Recent searches',
            end: TextButton(onPressed: core.clearSearches, child: const Text('Clear')),
          ),
          for (final terms in searches)
            ListTile(
              minTileHeight: 52,
              leading: const Icon(LucideIcons.history, size: 20),
              title: Text(terms, maxLines: 2, overflow: .ellipsis),
              onTap: () => onWrite(terms, whole: true),
            ),
          const Divider(),
        ],
        const ListHeading('Narrow a search'),
        for (final (write, example, about) in [
          ('from:', 'from:ada', 'Sent by someone, by their username'),
          ('in:', 'in:design', 'Sent in one channel'),
          ('on:', 'on:$today', 'Sent on one day'),
          ('before:', 'before:$today', 'Sent before a day'),
          ('after:', 'after:$today', 'Sent after a day'),
          ('"', '"release notes"', 'With exactly these words'),
          ('-', '-lunch', 'Without a word'),
        ])
          ListTile(
            minTileHeight: 60,
            title: Text(example, style: text.bodyLarge),
            subtitle: Text(about),
            onTap: () => onWrite(write),
          ),
      ],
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
                final DraftRow(:channel, :rootId, text: draft, :files, :at) = rows[index];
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
                        if (draft.trim().isNotEmpty)
                          Text(draft, maxLines: 3, overflow: .ellipsis, style: text.bodyLarge),
                        if (files.isNotEmpty)
                          Row(
                            spacing: 6,
                            children: [
                              Icon(LucideIcons.paperclip, size: 16, color: quiet.color),
                              Expanded(
                                child: Text(
                                  files.map((file) => file.name).join(', '),
                                  overflow: .ellipsis,
                                  style: quiet,
                                ),
                              ),
                            ],
                          ),
                      ],
                    ),
                  ),
                );
              },
            ),
    );
  }
}

/// Who someone is and what can be done with them. [onAdmin] makes them an admin
/// of the channel they are listed in, or no longer one.
Future<void> showPerson(
  BuildContext context,
  PersonRow person, {
  VoidCallback? onAdmin,
  VoidCallback? onRemove,
}) => showModalBottomSheet<void>(
  context: context,
  useSafeArea: true,
  isScrollControlled: true,
  sheetAnimationStyle: MediaQuery.reduceMotionOf(context) ? .noAnimation : null,
  builder: (sheet) => SafeArea(
    child: SingleChildScrollView(
      child: Column(
        mainAxisSize: .min,
        children: [
          const SheetHandle(),
          PersonTile(person),
          const Divider(),
          SheetAction(
            LucideIcons.messageCircle,
            'Message',
            onTap: () {
              Navigator.pop(sheet);
              messagePerson(context, person.id);
            },
          ),
          if (onAdmin != null)
            SheetAction(
              person.admin ? LucideIcons.shieldOff : LucideIcons.shield,
              person.admin ? 'Remove as channel admin' : 'Make channel admin',
              onTap: () {
                Navigator.pop(sheet);
                onAdmin();
              },
            ),
          if (onRemove != null)
            SheetAction(
              LucideIcons.userMinus,
              'Remove from channel',
              danger: true,
              onTap: () {
                Navigator.pop(sheet);
                onRemove();
              },
            ),
        ],
      ),
    ),
  ),
);

/// The direct message with someone, which the server may have to make. Null
/// when it does not.
Future<ChannelRow?> directWith(BuildContext context, String userId) async {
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
  return channel;
}

/// Opens the direct message with someone.
Future<void> messagePerson(BuildContext context, String userId, {bool replace = false}) async {
  final channel = await directWith(context, userId);
  if (channel != null && context.mounted) {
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
