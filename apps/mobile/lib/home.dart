import 'package:cupertino_ui/cupertino_ui.dart' show CupertinoTabBar;
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'activity.dart';
import 'conversation.dart';
import 'channels.dart';
import 'core.dart';
import 'dates.dart';
import 'lists.dart';
import 'mfa.dart';
import 'parts.dart';
import 'servers.dart';
import 'src/rust/api/rows.dart';
import 'you.dart';

/// The four tabs. Each keeps its place while another is open.
class const Shell({super.key}) extends StatelessWidget {
  static const _tabs = [ChannelsTab(), MessagesTab(), ActivityTab(), YouTab()];

  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    final core = Core.of(context);
    final waiting = core.messages.fold(0, (sum, row) => sum + row.mentions);
    final shell = Scaffold(
      body: IndexedStack(
        index: core.tab,
        children: [
          // A tab out of sight is not drawn again, so a spinner left in one
          // would turn for ever.
          for (final (at, tab) in _tabs.indexed)
            TickerMode(
              enabled: at == core.tab,
              child: Core(core: core, shown: at == core.tab, child: tab),
            ),
        ],
      ),
      bottomNavigationBar: Column(
        mainAxisSize: .min,
        children: [
          const OfflineNote(),
          // The bar has a fixed height, so its labels only grow a little.
          MediaQuery.withClampedTextScaling(
            maxScaleFactor: 1.3,
            child: CupertinoTabBar(
              currentIndex: core.tab,
              onTap: core.showTab,
              iconSize: 24,
              backgroundColor: colors.surface,
              activeColor: colors.primary,
              inactiveColor: colors.onSurfaceVariant,
              border: Border(top: BorderSide(color: colors.outlineVariant)),
              height: 54,
              items: [
                _tabItem('Home', LucideIcons.house),
                _tabItem('Messages', LucideIcons.messageCircle, waiting),
                _tabItem('Activity', LucideIcons.bell, core.unreadMentions),
                _tabItem('You', LucideIcons.userRound),
              ],
            ),
          ),
        ],
      ),
    );
    // Android's back goes Home before it leaves the app.
    return PopScope(
      canPop: core.tab == 0,
      onPopInvokedWithResult: (popped, _) {
        if (!popped) core.showTab(0);
      },
      child: shell,
    );
  }
}

BottomNavigationBarItem _tabItem(String label, IconData icon, [int count = 0]) =>
    BottomNavigationBarItem(
      label: label,
      // Keeps the icon and its badge clear of the line above the bar.
      icon: Padding(
        padding: const .only(top: 4),
        child: Semantics(
          value: count > 0 ? mentionWords(count) : null,
          excludeSemantics: true,
          child: Badge.count(
            count: count,
            isLabelVisible: count > 0,
            offset: const Offset(8, -2),
            child: Icon(icon),
          ),
        ),
      ),
    );

/// The team's channels under the user's own categories.
class const ChannelsTab({super.key}) extends StatefulWidget {
  @override
  State<ChannelsTab> createState() => _ChannelsTabState();
}

class _ChannelsTabState extends State<ChannelsTab> {
  final _collapsed = <String>{};
  final _search = TextEditingController();
  String _written = '';
  String get _filter => _written.toLowerCase();

  @override
  void dispose() {
    _search.dispose();
    super.dispose();
  }

  void _find(String terms) => _push(context, SearchScreen(terms));

  bool _shows(ChannelSection section, ChannelRow row) => _filter.isEmpty
      // A closed category still shows what is unread, as in Mattermost.
      ? !_collapsed.contains(section.id) || row.unread || row.mentions > 0
      : row.name.toLowerCase().contains(_filter);

  @override
  Widget build(BuildContext context) {
    final core = Core.of(context);
    final sections = [
      for (final section in core.sections)
        (section, section.channels.where((row) => _shows(section, row)).toList()),
    ];
    final people = _filter.isEmpty
        ? const <ChannelRow>[]
        : core.messages.where((row) => row.name.toLowerCase().contains(_filter)).toList();
    final screen = Scaffold(
      appBar: AppBar(title: const TeamTitle(), actions: const [NewMessageButton()]),
      body: CustomScrollView(
        keyboardDismissBehavior: .onDrag,
        slivers: [
          SliverToBoxAdapter(
            child: SearchBox(
              'Search',
              controller: _search,
              onChanged: (text) => setState(() => _written = text),
              onSearch: _find,
            ),
          ),
          if (core.needsMfa) const SliverToBoxAdapter(child: _MfaNeeded()),
          if (_filter.isEmpty && core.teams.isNotEmpty)
            SliverList.list(
              children: [
                if (core.me?.display.threads ?? true)
                  HomeRow(
                    icon: LucideIcons.messageSquareText,
                    label: 'Threads',
                    note: core.unreadThreads > 0 ? '${core.unreadThreads} new' : null,
                    strong: core.unreadThreads > 0,
                    onTap: () => _push(context, const ThreadsScreen()),
                  ),
                HomeRow(
                  icon: LucideIcons.pencilLine,
                  label: 'Drafts',
                  note: core.drafts.isEmpty ? null : '${core.drafts.length}',
                  onTap: () => _push(context, const DraftsScreen()),
                ),
                HomeRow(
                  icon: LucideIcons.bookmark,
                  label: 'Saved',
                  onTap: () => openSaved(context),
                ),
              ],
            ),
          if (_filter.isNotEmpty && core.teams.isNotEmpty)
            SliverToBoxAdapter(
              child: HomeRow(
                icon: LucideIcons.search,
                label: 'Search for “$_written”',
                onTap: () => _find(_written),
              ),
            ),
          if (core.teams.isEmpty && !core.needsMfa)
            SliverFillRemaining(
              hasScrollBody: false,
              child: core.loaded
                  ? const EmptyNote('You are not in a team yet. Ask someone at work to invite you.')
                  : const Center(child: CircularProgressIndicator.adaptive()),
            ),
          for (final (section, rows) in sections)
            if (_filter.isEmpty || rows.isNotEmpty)
              SliverMainAxisGroup(
                key: ValueKey(section.id),
                slivers: [
                  PinnedHeaderSliver(
                    child: SectionHeader(
                      section.title,
                      open: !_collapsed.contains(section.id),
                      onTap: () => setState(() {
                        if (!_collapsed.remove(section.id)) _collapsed.add(section.id);
                      }),
                    ),
                  ),
                  SliverList.builder(
                    itemCount: rows.length,
                    itemBuilder: (context, index) => ChannelTile(rows[index]),
                  ),
                ],
              ),
          SliverList.builder(
            itemCount: people.length,
            itemBuilder: (context, index) => MessageTile(people[index]),
          ),
          if (_filter.isNotEmpty &&
              people.isEmpty &&
              sections.every((section) => section.$2.isEmpty))
            const SliverToBoxAdapter(child: EmptyNote('No channel or person has that name.')),
          if (_filter.isEmpty && core.teams.isNotEmpty && core.rights.browse)
            SliverToBoxAdapter(
              child: HomeRow(
                icon: LucideIcons.plus,
                label: 'Browse channels',
                onTap: () => openBrowse(context),
              ),
            ),
          const SliverPadding(padding: .only(bottom: 16)),
        ],
      ),
    );
    // Android's back ends the search first, while this tab is the open one.
    return PopScope(
      canPop: _written.isEmpty || !Visibility.of(context),
      onPopInvokedWithResult: (popped, _) {
        if (popped || !Visibility.of(context)) return;
        _search.clear();
        FocusManager.instance.primaryFocus?.unfocus();
      },
      child: screen,
    );
  }
}

void _push(BuildContext context, Widget screen) =>
    Navigator.push(context, MaterialPageRoute<void>(builder: (_) => screen));

/// Starts a message to someone.
class const NewMessageButton({super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => IconButton(
    tooltip: 'New message',
    onPressed: () => _push(context, const NewMessageScreen()),
    icon: const Icon(LucideIcons.squarePen, size: 22),
  );
}

/// One line of Home: a channel, or a list such as Drafts.
class const HomeRow({
  super.key,
  required final IconData icon,
  required final String label,
  required final VoidCallback onTap,
  final String? note,
  final bool strong = false,
  final Widget? badge,

  /// What only its icon or its color shows, for a screen reader.
  final List<String> about = const [],
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    final text = TextTheme.of(context);
    final color = strong ? colors.onSurface : colors.onSurfaceVariant;
    final weight = strong ? FontWeight.w600 : FontWeight.w400;
    return Semantics(
      button: true,
      value: [...about, if (strong) 'Unread'].join(', '),
      child: InkWell(
        onTap: onTap,
        child: Container(
          constraints: const BoxConstraints(minHeight: 44),
          padding: const .symmetric(horizontal: 16, vertical: 4),
          child: Row(
            spacing: 12,
            children: [
              Icon(icon, size: 20, color: color),
              Expanded(
                child: Text(
                  label,
                  overflow: .ellipsis,
                  style: text.bodyLarge!.copyWith(color: color, fontWeight: weight),
                ),
              ),
              if (note case final note?)
                Text(
                  note,
                  style: text.labelLarge!.copyWith(color: color, fontWeight: weight),
                ),
              ?badge,
            ],
          ),
        ),
      ),
    );
  }
}

/// The open team's name, which lists the others when there are any.
class const TeamTitle({super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final core = Core.of(context);
    final colors = ColorScheme.of(context);
    final team = core.teams.where((team) => team.id == core.teamId).firstOrNull;
    if (team == null) return const SizedBox.shrink();
    final servers = core.accounts.all.where((account) => account != core.accounts.current);
    final hasMenu = core.teams.length > 1 || servers.isNotEmpty;
    final waiting = servers.fold(0, (sum, server) => sum + core.mentionsOn(server));
    final title = Row(
      mainAxisSize: .min,
      spacing: 10,
      children: [
        Badge(
          isLabelVisible: waiting > 0,
          label: Text(
            waiting > 99 ? '99+' : '$waiting',
            semanticsLabel: '$waiting on other servers',
          ),
          child: ExcludeSemantics(
            child: Container(
              width: 32,
              height: 32,
              alignment: .center,
              decoration: ShapeDecoration(
                color: colors.primary,
                shape: const RoundedSuperellipseBorder(borderRadius: .all(.circular(9))),
              ),
              child: Text(
                initials(team.name),
                textScaler: .noScaling,
                style: TextStyle(fontSize: 14, fontWeight: .w600, color: colors.onPrimary),
              ),
            ),
          ),
        ),
        Flexible(
          child: Text(team.name, overflow: .ellipsis, style: TextTheme.of(context).titleLarge),
        ),
        if (hasMenu) Icon(LucideIcons.chevronDown, size: 18, color: colors.onSurfaceVariant),
      ],
    );
    if (!hasMenu) return title;
    return MenuAnchor(
      menuChildren: [
        for (final other in core.teams)
          MenuItemButton(
            onPressed: () => core.showTeam(other.id),
            leadingIcon: Icon(other.id == team.id ? LucideIcons.check : null, size: 20),
            trailingIcon: other.mentions > 0 ? MentionBadge(other.mentions) : null,
            child: Semantics(
              selected: other.id == team.id,
              value: other.unread ? 'Unread' : null,
              child: Text(other.name, style: TextStyle(fontWeight: other.unread ? .w600 : .w400)),
            ),
          ),
        if (servers.isNotEmpty) const Divider(),
        for (final server in servers)
          MenuItemButton(
            onPressed: () => openServer(context, server),
            leadingIcon: const Icon(LucideIcons.server, size: 20),
            trailingIcon: core.mentionsOn(server) > 0
                ? MentionBadge(core.mentionsOn(server))
                : null,
            child: Semantics(
              value: core.isUnread(server) ? 'Unread' : null,
              child: Text(
                server.info.host,
                style: TextStyle(fontWeight: core.isUnread(server) ? .w600 : .w400),
              ),
            ),
          ),
      ],
      builder: (context, menu, _) => Semantics(
        button: true,
        child: InkWell(
          onTap: () => menu.isOpen ? menu.close() : menu.open(),
          child: ConstrainedBox(constraints: const BoxConstraints(minHeight: 44), child: title),
        ),
      ),
    );
  }
}

/// A category's name, which opens and closes it.
class const SectionHeader(
  final String title, {
  super.key,
  required final bool open,
  required final VoidCallback onTap,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    return Semantics(
      header: true,
      button: true,
      expanded: open,
      child: Material(
        color: colors.surface,
        child: InkWell(
          onTap: onTap,
          child: Container(
            constraints: const BoxConstraints(minHeight: 44),
            padding: const .fromLTRB(16, 8, 16, 0),
            child: Row(
              children: [
                Expanded(
                  child: Text(
                    title,
                    style: TextTheme.of(context).labelLarge!
                        .copyWith(color: colors.onSurfaceVariant),
                  ),
                ),
                AnimatedRotation(
                  turns: open ? 0 : -.25,
                  duration: MediaQuery.reduceMotionOf(context)
                      ? .zero
                      : const Duration(milliseconds: 150),
                  child: Icon(LucideIcons.chevronDown, size: 16, color: colors.onSurfaceVariant),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

class const ChannelTile(final ChannelRow row, {super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Opacity(
    opacity: row.muted ? .6 : 1,
    child: HomeRow(
      icon: switch (row.kind) {
        .public => LucideIcons.hash,
        .private => LucideIcons.lock,
        .group => LucideIcons.users,
        .direct => LucideIcons.userRound,
      },
      label: row.name,
      about: [if (row.kind == .private) 'Private', if (row.muted) 'Muted'],
      strong: row.unread || row.mentions > 0,
      badge: row.mentions > 0 ? MentionBadge(row.mentions) : null,
      onTap: () => openConversation(context, row),
    ),
  );
}

/// Direct and group messages, newest first.
class const MessagesTab({super.key}) extends StatefulWidget {
  @override
  State<MessagesTab> createState() => _MessagesTabState();
}

class _MessagesTabState extends State<MessagesTab> {
  String _filter = '';

  @override
  Widget build(BuildContext context) {
    final core = Core.of(context);
    final rows = core.messages.where((row) => row.name.toLowerCase().contains(_filter)).toList();
    return Scaffold(
      appBar: AppBar(
        title: Text('Messages', style: TextTheme.of(context).headlineMedium),
        actions: const [NewMessageButton()],
      ),
      body: Column(
        children: [
          SearchBox(
            'Search people',
            onChanged: (text) => setState(() => _filter = text.toLowerCase()),
          ),
          Expanded(
            child: core.messages.isEmpty && !core.loaded && !core.needsMfa
                ? const Center(child: CircularProgressIndicator.adaptive())
                : rows.isEmpty
                ? EmptyNote(_filter.isEmpty ? 'No messages yet.' : 'Nobody here has that name.')
                : ListView.builder(
                    keyboardDismissBehavior: .onDrag,
                    itemCount: rows.length,
                    itemBuilder: (context, index) => MessageTile(rows[index]),
                  ),
          ),
        ],
      ),
    );
  }
}

/// A direct or group message, with the last thing said in it.
class const MessageTile(final ChannelRow row, {super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    final text = TextTheme.of(context);
    final strong = row.unread || row.mentions > 0;
    return Semantics(
      button: true,
      value: [?presenceWord(row.presence), if (strong) 'Unread'].join(', '),
      child: InkWell(
        onTap: () => openConversation(context, row),
        child: Container(
          constraints: const BoxConstraints(minHeight: 72),
          padding: const .symmetric(horizontal: 16, vertical: 8),
          child: Row(
            spacing: 12,
            children: [
              if (row.userId case final userId?)
                PresenceAvatar(userId: userId, name: row.name, presence: row.presence)
              else
                CircleAvatar(
                  radius: 23,
                  backgroundColor: colors.surfaceContainer,
                  child: Icon(LucideIcons.users, size: 20, color: colors.onSurfaceVariant),
                ),
              Expanded(
                child: Column(
                  crossAxisAlignment: .start,
                  children: [
                    Row(
                      crossAxisAlignment: .baseline,
                      textBaseline: .alphabetic,
                      spacing: 8,
                      children: [
                        Expanded(
                          child: Text(
                            row.isMe ? '${row.name} (you)' : row.name,
                            overflow: .ellipsis,
                            style: text.bodyLarge!.copyWith(fontWeight: strong ? .w600 : .w400),
                          ),
                        ),
                        if (row.lastPostAt > 0)
                          ConstrainedBox(
                            constraints: const BoxConstraints(maxWidth: 120),
                            child: Text(
                              Moment(row.lastPostAt).short(context),
                              textAlign: .end,
                              style: text.bodySmall!.copyWith(color: colors.onSurfaceVariant),
                            ),
                          ),
                      ],
                    ),
                    if (row.preview.isNotEmpty || strong)
                      Row(
                        spacing: 8,
                        children: [
                          Expanded(
                            child: Text(
                              row.preview,
                              maxLines: 1,
                              overflow: .ellipsis,
                              style: text.bodyMedium!.copyWith(
                                color: strong ? null : colors.onSurfaceVariant,
                              ),
                            ),
                          ),
                          if (strong)
                            Container(
                              width: 10,
                              height: 10,
                              decoration: ShapeDecoration(
                                color: colors.primary,
                                shape: const CircleBorder(),
                              ),
                            ),
                        ],
                      ),
                  ],
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

/// Why nothing new comes from a server that wants multi-factor authentication
/// first.
class const _MfaNeeded() extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Padding(
    padding: const .all(16),
    child: Column(
      crossAxisAlignment: .stretch,
      spacing: 16,
      children: [
        const Text(
          'This server requires multi-factor authentication. Set it up to see your teams and '
          'messages.',
        ),
        FilledButton(
          onPressed: () => _push(context, const MfaScreen()),
          child: const Text('Set up'),
        ),
      ],
    ),
  );
}
