import 'dart:async';

import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'conversation.dart';
import 'core.dart';
import 'form.dart';
import 'lists.dart';
import 'message.dart';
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
    ScaffoldMessenger.of(context).removeCurrentSnackBar();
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

  Future<void> _archive(BuildContext context) async {
    final sure = await confirm(
      context,
      title: 'Archive ${channel.name}?',
      text:
          "Nobody can post in it any more and it leaves everyone's list. "
          'Its messages and files stay on the server.',
      action: 'Archive',
    );
    if (!sure || !context.mounted) return;
    unawaited(rust.archiveChannel(channelId: channel.id));
    Navigator.popUntil(context, (route) => route.isFirst);
  }

  @override
  Widget build(BuildContext context) {
    final core = Core.of(context);
    final row = core.latest(channel);
    final about = core.about[row.id];
    final text = TextTheme.of(context);
    final quiet = text.bodySmall!.copyWith(color: ColorScheme.of(context).onSurfaceVariant);
    final facts = [
      ('Name', Text(row.name)),
      if (row.purpose.isNotEmpty) ('Purpose', Text(row.purpose)),
      if (about != null && about.header.isNotEmpty) ('Header', Blocks(about.headerBlocks)),
      (
        'Who can join',
        Text(switch (row.kind) {
          .public => 'Anyone in the team',
          .private => 'Only people who are invited',
          .direct || .group => 'Only the people in it',
        }),
      ),
    ];
    return Scaffold(
      appBar: AppBar(
        titleSpacing: 0,
        title: const Text('Details'),
        bottom: const BarLine(),
        actions: [
          if (about?.canEdit ?? false)
            TextButton(
              onPressed: () => Navigator.push(
                context,
                MaterialPageRoute<void>(builder: (_) => EditChannelScreen(row)),
              ),
              child: const Text('Edit'),
            ),
        ],
      ),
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
                  DefaultTextStyle.merge(style: text.bodyLarge, child: value),
                ],
              ),
            ),
          const Divider(),
          _Setting(
            title: 'Favorite',
            about: 'Shown in Favorites on Home.',
            icon: LucideIcons.star,
            value: row.favorite,
            onChanged: (on) => rust.favoriteChannel(channelId: row.id, favorite: on),
          ),
          _Setting(
            title: 'Mute',
            about: 'Only mentions show as unread.',
            icon: LucideIcons.bellOff,
            value: row.muted,
            onChanged: (on) => rust.muteChannel(channelId: row.id, mute: on),
          ),
          _More(
            icon: LucideIcons.pin,
            title: 'Pinned messages',
            count: about?.pinned ?? 0,
            onTap: () => openPinned(context, row),
          ),
          _More(
            icon: LucideIcons.paperclip,
            title: 'Files',
            onTap: () => openChannelFiles(context, row),
          ),
          if (row.kind case .public || .private)
            _More(
              icon: LucideIcons.users,
              title: 'Members',
              count: row.members,
              onTap: () => _openMembers(context, row),
            ),
          if (row.canLeave)
            _More(
              icon: LucideIcons.logOut,
              title: 'Leave channel',
              danger: true,
              onTap: () => _leave(context),
            ),
          if (about?.canArchive ?? false)
            _More(
              icon: LucideIcons.archive,
              title: 'Archive channel',
              danger: true,
              onTap: () => _archive(context),
            ),
        ],
      ),
    );
  }
}

/// A row of a channel's details that leads somewhere, or in red one that does
/// something that is not easily taken back.
class const _More({
  required final IconData icon,
  required final String title,
  required final VoidCallback onTap,
  final int count = 0,
  final bool danger = false,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    final text = TextTheme.of(context);
    final color = danger ? colors.error : null;
    return ListTile(
      minTileHeight: 52,
      iconColor: color,
      leading: Icon(icon, size: 20),
      title: Text(title, style: text.bodyLarge!.copyWith(color: color)),
      trailing: danger
          ? null
          : Row(
              mainAxisSize: .min,
              spacing: 8,
              children: [
                if (count > 0)
                  Text('$count', style: text.bodySmall!.copyWith(color: colors.onSurfaceVariant)),
                Icon(LucideIcons.chevronRight, size: 20, color: colors.onSurfaceVariant),
              ],
            ),
      onTap: onTap,
    );
  }
}

/// A setting of a channel that is on or off. It changes at the touch, and back
/// when the server does not take it or does not answer.
class const _Setting({
  required final String title,
  required final String about,
  required final IconData icon,
  required final bool value,
  required final ValueChanged<bool> onChanged,
}) extends StatefulWidget {
  @override
  State<_Setting> createState() => _SettingState();
}

class _SettingState extends State<_Setting> {
  bool? _asked;
  Timer? _unanswered;
  late final StreamSubscription<String> _failures;

  @override
  void initState() {
    super.initState();
    _failures = Core.read(context).failures.stream.listen((_) => _goBack());
  }

  @override
  void didUpdateWidget(_Setting old) {
    super.didUpdateWidget(old);
    if (widget.value == _asked) _settle();
  }

  @override
  void dispose() {
    _unanswered?.cancel();
    _failures.cancel();
    super.dispose();
  }

  void _settle() {
    _unanswered?.cancel();
    _asked = null;
  }

  void _goBack() => setState(_settle);

  void _change(bool value) {
    widget.onChanged(value);
    _unanswered?.cancel();
    _unanswered = Timer(const Duration(seconds: 10), _goBack);
    setState(() => _asked = value);
  }

  @override
  Widget build(BuildContext context) => SwitchListTile.adaptive(
    value: _asked ?? widget.value,
    onChanged: _change,
    secondary: Icon(widget.icon, size: 20),
    title: Text(widget.title),
    subtitle: Text(widget.about),
  );
}

/// Changes a channel's name, what it is for and its header.
class const EditChannelScreen(final ChannelRow channel, {super.key}) extends StatefulWidget {
  @override
  State<EditChannelScreen> createState() => _EditChannelScreenState();
}

class _EditChannelScreenState extends State<EditChannelScreen> {
  late final _name = TextEditingController(text: widget.channel.name);
  late final _purpose = TextEditingController(text: widget.channel.purpose);
  late final _header = TextEditingController(
    text: Core.read(context).about[widget.channel.id]?.header,
  );
  late final StreamSubscription<String> _failures;
  bool _saving = false;

  bool _isSaved(MattyCore core) {
    final row = core.latest(widget.channel);
    return row.name == _name.text.trim() &&
        row.purpose == _purpose.text.trim() &&
        (core.about[row.id]?.header ?? '') == _header.text.trim();
  }

  @override
  void initState() {
    super.initState();
    final core = Core.read(context);
    _failures = core.failures.stream.listen((_) {
      setState(() => _saving = false);
      core.look();
    });
  }

  @override
  void dispose() {
    _failures.cancel();
    _name.dispose();
    _purpose.dispose();
    _header.dispose();
    super.dispose();
  }

  Future<void> _save() async {
    final core = Core.read(context);
    // What was wrong the last time.
    ScaffoldMessenger.of(context).removeCurrentSnackBar();
    if (!_isSaved(core)) {
      unawaited(
        rust.changeChannel(
          channelId: widget.channel.id,
          name: _name.text,
          purpose: _purpose.text,
          header: _header.text,
        ),
      );
      setState(() => _saving = true);
      await core.until(() => !mounted || !_saving || _isSaved(core), const Duration(seconds: 30));
      if (!mounted) return;
      if (!_saving || !_isSaved(core)) {
        setState(() => _saving = false);
        return;
      }
    }
    Navigator.pop(context);
  }

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(
      titleSpacing: 0,
      title: const Text('Edit channel'),
      bottom: const BarLine(),
      actions: [
        ListenableBuilder(
          listenable: _name,
          builder: (context, _) => TextButton(
            onPressed: _saving || _name.text.trim().isEmpty ? null : _save,
            child: const Text('Save'),
          ),
        ),
      ],
    ),
    body: ListView(
      keyboardDismissBehavior: .onDrag,
      padding: const .all(16),
      children: [
        LabeledField(label: 'Name', controller: _name, words: true, action: .next),
        const SizedBox(height: 16),
        LabeledField(label: 'Purpose (optional)', controller: _purpose, action: .next),
        const SizedBox(height: 16),
        LabeledField(label: 'Header (optional)', controller: _header, long: true),
      ],
    ),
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

  /// What can be done with someone in the channel.
  Future<void> _show(PersonRow person) => showModalBottomSheet<void>(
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
            if (Core.read(context).about[widget.channel.id]?.canRemove ?? false)
              SheetAction(
                LucideIcons.userMinus,
                'Remove from channel',
                danger: true,
                onTap: () {
                  Navigator.pop(sheet);
                  _remove(person);
                },
              ),
          ],
        ),
      ),
    ),
  );

  Future<void> _remove(PersonRow person) async {
    final channel = Core.read(context).latest(widget.channel);
    final sure = await confirm(
      context,
      title: 'Remove ${person.name}?',
      text: channel.kind == .private
          ? 'Someone in ${channel.name} has to add them before they can come back.'
          : 'They can join ${channel.name} again whenever they like.',
      action: 'Remove',
    );
    if (sure) unawaited(rust.removeMember(channelId: channel.id, userId: person.id));
  }

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(
      titleSpacing: 0,
      title: const Text('Members'),
      actions: [
        if (Core.of(context).about[widget.channel.id]?.canAdd ?? true)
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
      row: (person) => PersonTile(
        person,
        onTap: person.id == Core.read(context).me?.id ? null : () => _show(person),
      ),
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
