import 'dart:async';

import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'conversation.dart';
import 'core.dart';
import 'form.dart';
import 'parts.dart';
import 'src/rust/api/actions.dart' as rust;
import 'src/rust/api/rows.dart';

/// How long a list may take before its screen opens without it.
const _patience = Duration(milliseconds: 400);

/// Opens the list of the team's channels, once they are there or it takes too long.
Future<void> openBrowse(BuildContext context) async {
  final core = Core.read(context);
  core.directory = null;
  unawaited(rust.browseChannels());
  await core.until(() => core.directory != null, _patience);
  if (!context.mounted) return;
  await Navigator.push(context, MaterialPageRoute<void>(builder: (_) => const BrowseScreen()));
}

/// What the server could not do shows at the bottom. A screen that waits for
/// it stops waiting.
mixin _Waits<T extends StatefulWidget> on State<T> {
  late final StreamSubscription<String> _failures;
  bool failed = false;

  @override
  void initState() {
    super.initState();
    _failures = Core.read(context).failures.stream.listen((_) => setState(() => failed = true));
  }

  @override
  void dispose() {
    _failures.cancel();
    super.dispose();
  }

  Widget waiting() => failed
      ? const EmptyNote('This could not be loaded. Go back and try again.')
      : const Center(child: CircularProgressIndicator.adaptive());
}

/// The team's channels, to join or open. [openBrowse] opens it.
class const BrowseScreen({super.key}) extends StatefulWidget {
  @override
  State<BrowseScreen> createState() => _BrowseScreenState();
}

class _BrowseScreenState extends State<BrowseScreen> with _Waits {
  late final StreamSubscription<ChannelRow> _opened;
  String _filter = '';

  /// The channel being joined.
  String? _joining;

  @override
  void initState() {
    super.initState();
    _opened = Core.read(context).opened.stream.listen((channel) {
      if (!mounted || channel.id != _joining) return;
      setState(() => _joining = null);
      rust.browseChannels();
      openConversation(context, channel);
    });
  }

  @override
  void dispose() {
    _opened.cancel();
    super.dispose();
  }

  void _tap(OpenChannel row) {
    if (row.joined) {
      openConversation(context, row.channel);
      return;
    }
    rust.joinChannel(channelId: row.channel.id);
    setState(() {
      _joining = row.channel.id;
      failed = false;
    });
  }

  @override
  Widget build(BuildContext context) {
    final all = Core.of(context).directory;
    final rows = [
      for (final row in all ?? const <OpenChannel>[])
        if ('${row.channel.name} ${row.channel.purpose}'.toLowerCase().contains(_filter)) row,
    ];
    return Scaffold(
      appBar: AppBar(
        titleSpacing: 0,
        title: const Text('Browse channels'),
        actions: [
          TextButton(
            onPressed: () => Navigator.push(
              context,
              MaterialPageRoute<void>(builder: (_) => const CreateChannelScreen()),
            ),
            child: const Text('Create'),
          ),
        ],
      ),
      body: Column(
        children: [
          SearchBox(
            'Search channels',
            onChanged: (text) => setState(() => _filter = text.toLowerCase()),
          ),
          const Divider(),
          Expanded(
            child: switch (rows) {
              _ when all == null => waiting(),
              [] => EmptyNote(
                _filter.isEmpty ? 'This team has no channels.' : 'No channel has that name.',
              ),
              _ => ListView.separated(
                keyboardDismissBehavior: .onDrag,
                itemCount: rows.length,
                separatorBuilder: (_, _) => const Divider(),
                itemBuilder: (context, index) => _OpenChannelTile(
                  rows[index],
                  joining: !failed && _joining == rows[index].channel.id,
                  onTap: () => _tap(rows[index]),
                ),
              ),
            },
          ),
        ],
      ),
    );
  }
}

class const _OpenChannelTile(
  final OpenChannel row, {
  required final bool joining,
  required final VoidCallback onTap,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    final text = TextTheme.of(context);
    final OpenChannel(:channel, :joined) = row;
    final about = [
      if (channel.members > 0) _people(channel.members),
      if (channel.purpose.isNotEmpty) channel.purpose,
    ].join(' · ');
    return MergeSemantics(
      child: Semantics(
        button: true,
        child: InkWell(
          onTap: joining ? null : onTap,
          child: Container(
            constraints: const BoxConstraints(minHeight: 60),
            padding: const .symmetric(horizontal: 16, vertical: 8),
            child: Row(
              spacing: 12,
              children: [
                Icon(
                  channel.kind == .private ? LucideIcons.lock : LucideIcons.hash,
                  size: 20,
                  color: colors.onSurfaceVariant,
                ),
                Expanded(
                  child: Column(
                    crossAxisAlignment: .start,
                    children: [
                      Text(channel.name, overflow: .ellipsis, style: text.bodyLarge),
                      if (about.isNotEmpty)
                        Text(
                          about,
                          maxLines: 2,
                          overflow: .ellipsis,
                          style: text.bodySmall!.copyWith(color: colors.onSurfaceVariant),
                        ),
                    ],
                  ),
                ),
                if (joining)
                  const SizedBox.square(
                    dimension: 20,
                    child: CircularProgressIndicator.adaptive(strokeWidth: 2),
                  )
                else
                  Text(
                    joined ? 'Joined' : 'Join',
                    style: text.labelLarge!.copyWith(
                      color: joined ? colors.onSurfaceVariant : colors.primary,
                    ),
                  ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

String _people(int count) => count == 1 ? '1 member' : '$count members';

/// Makes a new channel.
class const CreateChannelScreen({super.key}) extends StatefulWidget {
  @override
  State<CreateChannelScreen> createState() => _CreateChannelScreenState();
}

class _CreateChannelScreenState extends State<CreateChannelScreen> {
  final _name = TextEditingController();
  final _purpose = TextEditingController();
  late final StreamSubscription<ChannelRow> _opened;
  late final StreamSubscription<String> _failures;
  bool _private = false;
  bool _creating = false;

  @override
  void initState() {
    super.initState();
    final core = Core.read(context);
    _opened = core.opened.stream.listen((channel) {
      if (mounted && _creating) openConversation(context, channel, replace: true);
    });
    _failures = core.failures.stream.listen((_) => setState(() => _creating = false));
  }

  @override
  void dispose() {
    _opened.cancel();
    _failures.cancel();
    _name.dispose();
    _purpose.dispose();
    super.dispose();
  }

  void _create() {
    if (_creating || _name.text.trim().isEmpty) return;
    rust.createChannel(name: _name.text, purpose: _purpose.text, private: _private);
    setState(() => _creating = true);
  }

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(
      titleSpacing: 0,
      title: const Text('Create channel'),
      bottom: const BarLine(),
      actions: [
        ListenableBuilder(
          listenable: _name,
          builder: (context, _) => TextButton(
            onPressed: _creating || _name.text.trim().isEmpty ? null : _create,
            child: const Text('Create'),
          ),
        ),
      ],
    ),
    body: ListView(
      keyboardDismissBehavior: .onDrag,
      padding: const .symmetric(vertical: 16),
      children: [
        Padding(
          padding: const .symmetric(horizontal: 16),
          child: Column(
            spacing: 16,
            children: [
              LabeledField(label: 'Name', controller: _name, words: true, action: .next),
              LabeledField(label: 'Purpose (optional)', controller: _purpose, action: .done),
            ],
          ),
        ),
        const SizedBox(height: 8),
        SwitchListTile.adaptive(
          value: _private,
          onChanged: (value) => setState(() => _private = value),
          title: const Text('Private'),
          subtitle: Text(
            _private ? 'Only people who are invited can join.' : 'Anyone in the team can join.',
          ),
        ),
      ],
    ),
  );
}

/// What a channel is for and who is in it.
class const ChannelDetails(final ChannelRow channel, {super.key}) extends StatelessWidget {
  Future<void> _leave(BuildContext context) async {
    final sure = await confirm(
      context,
      title: 'Leave ${channel.name}?',
      text: channel.kind == .private
          ? 'Someone in it has to add you before you can come back.'
          : 'You can join again whenever you like.',
      action: 'Leave',
    );
    if (!sure || !context.mounted) return;
    unawaited(rust.leaveChannel(channelId: channel.id));
    Navigator.popUntil(context, (route) => route.isFirst);
  }

  @override
  Widget build(BuildContext context) {
    final row = Core.of(context).latest(channel);
    final text = TextTheme.of(context);
    final colors = ColorScheme.of(context);
    final quiet = text.bodySmall!.copyWith(color: colors.onSurfaceVariant);
    final facts = [
      ('Name', row.name),
      if (row.purpose.isNotEmpty) ('Purpose', row.purpose),
      (
        'Who can join',
        switch (row.kind) {
          .public => 'Anyone in the team',
          .private => 'Only people who are invited',
          .direct || .group => 'Only the people in it',
        },
      ),
    ];
    return Scaffold(
      appBar: AppBar(titleSpacing: 0, title: const Text('Details'), bottom: const BarLine()),
      body: ListView(
        padding: const .symmetric(vertical: 16),
        children: [
          for (final (label, value) in facts)
            Padding(
              padding: const .fromLTRB(16, 0, 16, 16),
              child: Column(
                crossAxisAlignment: .start,
                children: [
                  Text(label, style: quiet),
                  Text(value, style: text.bodyLarge),
                ],
              ),
            ),
          const Divider(),
          _MuteTile(row),
          if (row.kind case .public || .private)
            ListTile(
              minTileHeight: 52,
              leading: const Icon(LucideIcons.users, size: 20),
              title: Text('Members', style: text.bodyLarge),
              trailing: Row(
                mainAxisSize: .min,
                spacing: 8,
                children: [
                  if (row.members > 0) Text('${row.members}', style: quiet),
                  Icon(LucideIcons.chevronRight, size: 20, color: colors.onSurfaceVariant),
                ],
              ),
              onTap: () => _openMembers(context, row),
            ),
          if (row.canLeave)
            ListTile(
              minTileHeight: 52,
              iconColor: colors.error,
              leading: const Icon(LucideIcons.logOut, size: 20),
              title: Text('Leave channel', style: text.bodyLarge!.copyWith(color: colors.error)),
              onTap: () => _leave(context),
            ),
        ],
      ),
    );
  }
}

/// Whether a channel is muted. It changes at the touch, and back when the
/// server does not take it.
class const _MuteTile(final ChannelRow channel) extends StatefulWidget {
  @override
  State<_MuteTile> createState() => _MuteTileState();
}

class _MuteTileState extends State<_MuteTile> {
  bool? _asked;
  late final StreamSubscription<String> _failures;

  @override
  void initState() {
    super.initState();
    _failures = Core.read(context).failures.stream.listen((_) => setState(() => _asked = null));
  }

  @override
  void didUpdateWidget(_MuteTile old) {
    super.didUpdateWidget(old);
    if (widget.channel.muted == _asked) _asked = null;
  }

  @override
  void dispose() {
    _failures.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => SwitchListTile.adaptive(
    value: _asked ?? widget.channel.muted,
    onChanged: (mute) {
      rust.muteChannel(channelId: widget.channel.id, mute: mute);
      setState(() => _asked = mute);
    },
    secondary: const Icon(LucideIcons.bellOff, size: 20),
    title: const Text('Mute'),
    subtitle: const Text('Only mentions show as unread.'),
  );
}

Future<void> _openMembers(BuildContext context, ChannelRow channel) async {
  final core = Core.read(context);
  unawaited(rust.loadMembers(channelId: channel.id));
  await core.until(() => core.members.containsKey(channel.id), _patience);
  if (!context.mounted) return;
  await Navigator.push(context, MaterialPageRoute<void>(builder: (_) => MembersScreen(channel)));
}

/// Everyone in a channel.
class const MembersScreen(final ChannelRow channel, {super.key}) extends StatefulWidget {
  @override
  State<MembersScreen> createState() => _MembersScreenState();
}

class _MembersScreenState extends State<MembersScreen> with _Waits {
  String _filter = '';

  Future<void> _add() async {
    final core = Core.read(context);
    core.addable.remove(widget.channel.id);
    unawaited(rust.findAddable(channelId: widget.channel.id));
    await core.until(() => core.addable.containsKey(widget.channel.id), _patience);
    if (!mounted) return;
    await Navigator.push(
      context,
      MaterialPageRoute<void>(builder: (_) => AddPeopleScreen(widget.channel)),
    );
  }

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(
      titleSpacing: 0,
      title: const Text('Members'),
      actions: [
        IconButton(
          tooltip: 'Add people',
          onPressed: _add,
          icon: const Icon(LucideIcons.userPlus, size: 22),
        ),
      ],
    ),
    body: _PeopleList(
      Core.of(context).members[widget.channel.id],
      waiting: waiting,
      filter: _filter,
      onFilter: (text) => setState(() => _filter = text),
      row: PersonTile.new,
    ),
  );
}

/// People of the team to add to a channel.
class const AddPeopleScreen(final ChannelRow channel, {super.key}) extends StatefulWidget {
  @override
  State<AddPeopleScreen> createState() => _AddPeopleScreenState();
}

class _AddPeopleScreenState extends State<AddPeopleScreen> with _Waits {
  final _chosen = <String>{};
  String _filter = '';

  void _add() {
    rust.addMembers(channelId: widget.channel.id, userIds: _chosen.toList());
    Navigator.pop(context);
  }

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(
      titleSpacing: 0,
      title: const Text('Add people'),
      actions: [
        TextButton(
          onPressed: _chosen.isEmpty ? null : _add,
          child: Text(_chosen.isEmpty ? 'Add' : 'Add ${_chosen.length}'),
        ),
      ],
    ),
    body: _PeopleList(
      Core.of(context).addable[widget.channel.id],
      waiting: waiting,
      filter: _filter,
      nobody: 'Everyone in the team is in this channel.',
      onFilter: (text) => setState(() => _filter = text),
      row: (person) => PersonTile(
        person,
        chosen: _chosen.contains(person.id),
        onTap: () => setState(() {
          if (!_chosen.remove(person.id)) _chosen.add(person.id);
        }),
      ),
    ),
  );
}

/// People with a box to find one.
class const _PeopleList(
  final List<PersonRow>? people, {
  required final Widget Function() waiting,
  required final String filter,
  required final ValueChanged<String> onFilter,
  required final Widget Function(PersonRow person) row,
  final String nobody = 'Nobody is in this channel.',
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final rows = [...?people?.where((person) => person.matches(filter))];
    return Column(
      children: [
        SearchBox('Search people', onChanged: (text) => onFilter(text.toLowerCase())),
        Expanded(
          child: switch (rows) {
            _ when people == null => waiting(),
            [] => EmptyNote(filter.isEmpty ? nobody : 'Nobody has that name.'),
            _ => ListView.builder(
              keyboardDismissBehavior: .onDrag,
              itemCount: rows.length,
              itemBuilder: (context, index) => row(rows[index]),
            ),
          },
        ),
      ],
    );
  }
}

extension PersonSearch on PersonRow {
  /// [filter] is in lower case.
  bool matches(String filter) => name.toLowerCase().contains(filter) || username.contains(filter);
}

/// One person in a list. With [chosen] it can be ticked.
class const PersonTile(
  final PersonRow person, {
  super.key,
  final VoidCallback? onTap,
  final bool? chosen,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final PersonRow(:id, :name, :username, :presence) = person;
    final colors = ColorScheme.of(context);
    return Semantics(
      checked: chosen,
      child: ListTile(
        minTileHeight: 60,
        leading: PresenceAvatar(userId: id, name: name, presence: presence, size: 40),
        title: Text(name, style: TextTheme.of(context).bodyLarge),
        subtitle: Text('@$username'),
        trailing: switch (chosen) {
          null => null,
          true => Icon(LucideIcons.circleCheck, size: 24, color: colors.primary),
          false => Icon(LucideIcons.circle, size: 24, color: colors.outline),
        },
        onTap: onTap,
      ),
    );
  }
}
