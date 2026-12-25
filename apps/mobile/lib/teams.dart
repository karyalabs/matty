import 'dart:async';

import 'package:flutter/services.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'channels.dart';
import 'core.dart';
import 'form.dart';
import 'groups.dart';
import 'lists.dart';
import 'parts.dart';
import 'servers.dart';
import 'src/rust/api/rows.dart';
import 'src/rust/api/teams.dart' as rust;

/// How long a list may take before its screen opens without it.
const _patience = Duration(milliseconds: 400);

Future<void> _push(BuildContext context, Widget screen) =>
    Navigator.push(context, MaterialPageRoute<void>(builder: (_) => screen));

void _say(BuildContext context, String text) => ScaffoldMessenger.of(context)
  ..hideCurrentSnackBar()
  ..showSnackBar(SnackBar(content: Text(text)));

/// The user's teams and other servers, to go there, and what they may do with
/// the open team.
Future<void> showTeamMenu(BuildContext context) => showSheet(context, (sheet, close) {
  final core = Core.of(sheet);
  final MattyCore(:teams, :teamId, :rights, :groups, :accounts) = core;
  final servers = accounts.all.where((account) => account != accounts.current);
  Widget? badge(int mentions) => mentions > 0 ? MentionBadge(mentions) : null;
  return [
    for (final team in teams)
      Semantics(
        selected: team.id == teamId,
        child: SheetAction(
          team.id == teamId ? LucideIcons.check : null,
          team.name,
          strong: team.unread,
          trailing: badge(team.mentions),
          onTap: () => close(() => core.showTeam(team.id)),
        ),
      ),
    for (final server in servers)
      SheetAction(
        LucideIcons.server,
        server.info.host,
        strong: core.isUnread(server),
        trailing: badge(core.mentionsOn(server)),
        onTap: () => close(() => openServer(context, server)),
      ),
    if (teams.where((team) => team.id == teamId).firstOrNull case final team?) ...[
      const Divider(),
      for (final (icon, label, act) in [
        (LucideIcons.checkCheck, 'Mark all as read', () => _readAll(context, team)),
        (LucideIcons.users, 'People', () => _openPeople(context, team)),
        if (rights.invite)
          (LucideIcons.userPlus, 'Invite people', () => _openInvite(context, team)),
        if (groups != null)
          (LucideIcons.atSign, 'User groups', () => _push(context, const GroupsScreen())),
        if (rights.joinTeams) (LucideIcons.plus, 'Join another team', () => openJoinTeam(context)),
      ])
        SheetAction(icon, label, onTap: () => close(act)),
      if (rights.leave)
        SheetAction(
          LucideIcons.logOut,
          'Leave team',
          danger: true,
          onTap: () => close(() => _leave(context, team)),
        ),
    ],
  ];
});

Future<void> _readAll(BuildContext context, TeamTab team) async {
  final sure = await confirm(
    context,
    title: 'Mark all messages as read?',
    text:
        "This marks every message in ${team.name}'s channels, your direct messages and your "
        'threads as read.',
    action: 'Mark all read',
    danger: false,
  );
  if (sure) unawaited(rust.markTeamRead());
}

Future<void> _leave(BuildContext context, TeamTab team) async {
  final sure = await confirm(
    context,
    title: 'Leave ${team.name}?',
    text: "You'll leave all of its channels. To come back, join it again or ask for an invite.",
    action: 'Leave team',
  );
  if (sure) unawaited(rust.leaveTeam(teamId: team.id));
}

Future<void> _openPeople(BuildContext context, TeamTab team) async {
  final core = Core.read(context);
  unawaited(rust.loadTeamPeople(teamId: team.id));
  await core.until(() => core.members.containsKey(team.id), _patience);
  if (context.mounted) await _push(context, TeamPeopleScreen(team));
}

Future<void> _openInvite(BuildContext context, TeamTab team) async {
  final core = Core.read(context);
  core.invitable.remove(team.id);
  unawaited(rust.findInvitable(teamId: team.id));
  await core.until(() => core.invitable.containsKey(team.id), _patience);
  if (context.mounted) await _push(context, InviteScreen(team));
}

/// Opens the list of teams the user can join.
Future<void> openJoinTeam(BuildContext context) async {
  final core = Core.read(context);
  core.joinable = null;
  unawaited(rust.browseTeams());
  await core.until(() => core.joinable != null, _patience);
  if (context.mounted) await _push(context, const JoinTeamScreen());
}

/// What Home says to someone who is in no team.
class const NoTeams({super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final canJoin = Core.of(context).rights.joinTeams;
    return Column(
      mainAxisAlignment: .center,
      children: [
        EmptyNote(
          canJoin
              ? 'You are not in a team yet. Join one, or ask someone at work to invite you.'
              : 'You are not in a team yet. Ask someone at work to invite you.',
          padding: const .fromLTRB(32, 32, 32, 16),
        ),
        if (canJoin)
          FilledButton(onPressed: () => openJoinTeam(context), child: const Text('Join a team')),
      ],
    );
  }
}

/// Shows a team as soon as the user is in it.
mixin _JoinsTeams<T extends StatefulWidget> on State<T> {
  late final StreamSubscription<String> _joined;

  @override
  void initState() {
    super.initState();
    final core = Core.read(context);
    _joined = core.teamJoined.stream.listen((id) {
      if (!mounted) return;
      core.showTeam(id);
      Navigator.popUntil(context, (route) => route.isFirst);
    });
  }

  @override
  void dispose() {
    _joined.cancel();
    super.dispose();
  }
}

/// The teams anyone on the server can join. [openJoinTeam] opens it.
class const JoinTeamScreen({super.key}) extends StatefulWidget {
  @override
  State<JoinTeamScreen> createState() => _JoinTeamScreenState();
}

class _JoinTeamScreenState extends State<JoinTeamScreen> with Waits, _JoinsTeams {
  String _filter = '';

  /// The team being joined.
  String? _joining;

  void _join(rust.JoinableTeam team) {
    if (_joining != null && !failed) return;
    rust.joinTeam(teamId: team.id);
    setState(() {
      _joining = team.id;
      failed = false;
    });
  }

  @override
  Widget build(BuildContext context) {
    final all = Core.of(context).joinable;
    final rows = [
      for (final team in all ?? const <rust.JoinableTeam>[])
        if ('${team.name} ${team.about}'.toLowerCase().contains(_filter)) team,
    ];
    return Screen(
      appBar: AppBar(titleSpacing: 0, title: const Text('Join a team')),
      body: Column(
        children: [
          SearchBox(
            'Search teams',
            onChanged: (text) => setState(() => _filter = text.toLowerCase()),
          ),
          SettingRow(
            LucideIcons.link,
            'Join with an invite link',
            onTap: () => _push(context, const JoinByLinkScreen()),
          ),
          const Divider(),
          Expanded(
            child: switch (rows) {
              _ when all == null => waiting(),
              [] => SingleChildScrollView(
                child: EmptyNote(
                  _filter.isEmpty
                      ? 'No other teams are open to join. Ask a team admin for an invite link.'
                      : 'No team has that name.',
                ),
              ),
              _ => ListView.separated(
                keyboardDismissBehavior: .onDrag,
                itemCount: rows.length,
                separatorBuilder: (_, _) => const Divider(),
                itemBuilder: (context, index) => _JoinableTile(
                  rows[index],
                  joining: !failed && _joining == rows[index].id,
                  onTap: () => _join(rows[index]),
                ),
              ),
            },
          ),
        ],
      ),
    );
  }
}

class const _JoinableTile(
  final rust.JoinableTeam team, {
  required final bool joining,
  required final VoidCallback onTap,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final text = TextTheme.of(context);
    return ListTile(
      minTileHeight: 60,
      title: Text(team.name, style: text.bodyLarge),
      subtitle: team.about.isEmpty ? null : Text(team.about, maxLines: 2, overflow: .ellipsis),
      trailing: joining
          ? const SizedBox.square(
              dimension: 20,
              child: CircularProgressIndicator.adaptive(strokeWidth: 2),
            )
          : Text('Join', style: text.labelLarge!.copyWith(color: ColorScheme.of(context).primary)),
      onTap: onTap,
    );
  }
}

/// Joins the team of an invite link.
class const JoinByLinkScreen({super.key}) extends StatefulWidget {
  @override
  State<JoinByLinkScreen> createState() => _JoinByLinkScreenState();
}

class _JoinByLinkScreenState extends State<JoinByLinkScreen> with Waits, _JoinsTeams {
  final _link = TextEditingController();
  String? _problem;
  bool _joining = false;

  @override
  void dispose() {
    _link.dispose();
    super.dispose();
  }

  void _join() {
    if (_joining && !failed || _link.text.trim().isEmpty) return;
    ScaffoldMessenger.of(context).removeCurrentSnackBar();
    final problem = rust.joinTeamByLink(link: _link.text);
    setState(() {
      _problem = problem;
      _joining = problem == null;
      failed = false;
    });
  }

  @override
  Widget build(BuildContext context) => Screen(
    appBar: AppBar(titleSpacing: 0, title: const Text('Join with a link'), bottom: const BarLine()),
    body: ListView(
      padding: const .all(16),
      children: [
        LabeledField(
          label: 'Invite link',
          controller: _link,
          hint: 'Paste an invite link',
          keyboard: .url,
          action: .go,
          autofocus: true,
          problem: _problem,
          note: 'Someone in the team can copy it for you.',
          onChanged: (_) => setState(() => _problem = null),
          onSubmitted: _join,
        ),
        const SizedBox(height: 16),
        MainButton('Join team', busy: _joining && !failed, onPressed: _join),
      ],
    ),
  );
}

/// Everyone in a team.
class const TeamPeopleScreen(final TeamTab team, {super.key}) extends StatefulWidget {
  @override
  State<TeamPeopleScreen> createState() => _TeamPeopleScreenState();
}

class _TeamPeopleScreenState extends State<TeamPeopleScreen> with Waits {
  String _filter = '';

  Future<void> _remove(PersonRow person) async {
    final sure = await confirm(
      context,
      title: 'Remove ${person.name}?',
      text: 'They leave ${widget.team.name} and all of its channels.',
      action: 'Remove',
    );
    if (sure) unawaited(rust.removeFromTeam(teamId: widget.team.id, userId: person.id));
  }

  @override
  Widget build(BuildContext context) {
    final core = Core.of(context);
    final rights = core.rights;
    return Screen(
      appBar: AppBar(
        titleSpacing: 0,
        title: Text(widget.team.name),
        actions: [
          if (rights.invite)
            IconButton(
              tooltip: 'Invite people',
              onPressed: () => _openInvite(context, widget.team),
              icon: const Icon(LucideIcons.userPlus, size: 22),
            ),
        ],
      ),
      body: PeopleList(
        core.members[widget.team.id],
        waiting: waiting,
        filter: _filter,
        nobody: 'Nobody is in this team.',
        onFilter: (text) => setState(() => _filter = text),
        row: (person) => PersonTile(
          person,
          onTap: person.id == core.me?.id
              ? null
              : () => showPerson(
                  context,
                  person,
                  place: 'team',
                  onAdmin: rights.manage
                      ? () => rust.setTeamAdmin(
                          teamId: widget.team.id,
                          userId: person.id,
                          admin: !person.admin,
                        )
                      : null,
                  onRemove: rights.manage ? () => _remove(person) : null,
                ),
        ),
      ),
    );
  }
}

/// Adds people who are on the server to a team, and invites others with a link
/// or by email.
class const InviteScreen(final TeamTab team, {super.key}) extends StatefulWidget {
  @override
  State<InviteScreen> createState() => _InviteScreenState();
}

class _InviteScreenState extends State<InviteScreen> with Waits {
  final _chosen = <String>{};
  late final StreamSubscription<CoreEvent_Invited> _invited;
  String _filter = '';
  bool _adding = false;

  @override
  void initState() {
    super.initState();
    _invited = Core.read(context).invited.stream.listen((done) {
      if (!mounted || !_adding) return;
      final added = done.sent == 1 ? '1 person added' : '${done.sent} people added';
      _say(context, [if (done.sent > 0) added, ...done.refused].join('\n'));
      // Also closes the screen for emails, if it was opened meanwhile.
      Navigator.of(context)
        ..popUntil((route) => route == ModalRoute.of(context))
        ..pop();
    });
  }

  @override
  void dispose() {
    _invited.cancel();
    super.dispose();
  }

  void _add() {
    rust.addToTeam(teamId: widget.team.id, userIds: _chosen.toList());
    setState(() {
      _adding = true;
      failed = false;
    });
  }

  @override
  Widget build(BuildContext context) {
    final found = Core.of(context).invitable[widget.team.id];
    final busy = _adding && !failed;
    return Screen(
      appBar: AppBar(
        titleSpacing: 0,
        title: const Text('Invite people'),
        actions: [
          BarButton(
            _chosen.isEmpty ? 'Add' : 'Add ${_chosen.length}',
            onPressed: _chosen.isEmpty || busy ? null : _add,
          ),
        ],
      ),
      body: Column(
        children: [
          if (found?.link case final link?)
            SettingRow(
              LucideIcons.link,
              'Copy invite link',
              leads: false,
              onTap: () {
                Clipboard.setData(ClipboardData(text: link));
                _say(context, 'Invite link copied');
              },
            ),
          if (found?.byEmail ?? false)
            SettingRow(
              LucideIcons.mail,
              'Invite by email',
              onTap: () => _push(context, InviteByEmailScreen(widget.team)),
            ),
          Expanded(
            child: PeopleList(
              found?.rows,
              waiting: waiting,
              filter: _filter,
              nobody: 'Everyone on the server is already in this team.',
              onFilter: (text) => setState(() => _filter = text),
              row: (person) => PersonTile(
                person,
                chosen: _chosen.contains(person.id),
                onTap: () => setState(() {
                  if (!_chosen.remove(person.id)) _chosen.add(person.id);
                }),
              ),
            ),
          ),
        ],
      ),
    );
  }
}

/// Sends people who are not on the server an email with a link to join.
class const InviteByEmailScreen(final TeamTab team, {super.key}) extends StatefulWidget {
  @override
  State<InviteByEmailScreen> createState() => _InviteByEmailScreenState();
}

class _InviteByEmailScreenState extends State<InviteByEmailScreen> with Waits {
  final _addresses = TextEditingController();
  late final StreamSubscription<CoreEvent_Invited> _invited;
  String? _problem;
  bool _sending = false;

  @override
  void initState() {
    super.initState();
    _invited = Core.read(context).invited.stream.listen((done) {
      if (!mounted || !_sending) return;
      if (done.sent > 0) {
        _say(context, done.sent == 1 ? 'Invite sent' : '${done.sent} invites sent');
      }
      if (done.refused.isEmpty) {
        Navigator.pop(context);
      } else {
        setState(() {
          _sending = false;
          _problem = done.refused.join('\n');
        });
      }
    });
  }

  @override
  void dispose() {
    _invited.cancel();
    _addresses.dispose();
    super.dispose();
  }

  void _send() {
    if (rust.countAddresses(text: _addresses.text) == 0) {
      setState(() => _problem = 'Enter an email address, such as ada@example.com.');
      return;
    }
    rust.inviteByEmail(teamId: widget.team.id, addresses: _addresses.text);
    setState(() {
      _sending = true;
      _problem = null;
      failed = false;
    });
  }

  @override
  Widget build(BuildContext context) => Screen(
    appBar: AppBar(titleSpacing: 0, title: const Text('Invite by email'), bottom: const BarLine()),
    body: ListView(
      keyboardDismissBehavior: .onDrag,
      padding: const .all(16),
      children: [
        LabeledField(
          label: 'Email addresses',
          controller: _addresses,
          long: true,
          autofocus: true,
          keyboard: .emailAddress,
          problem: _problem,
          note: 'Separate them with commas. Each gets an email with a link to join.',
          onChanged: (_) => setState(() => _problem = null),
        ),
        const SizedBox(height: 16),
        MainButton('Send invites', busy: _sending && !failed, onPressed: _send),
      ],
    ),
  );
}
