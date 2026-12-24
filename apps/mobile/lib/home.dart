import 'package:material_ui/material_ui.dart';

import 'conversation.dart';
import 'core.dart';
import 'dates.dart';
import 'parts.dart';
import 'src/rust/api/actions.dart' as rust;
import 'src/rust/api/rows.dart';

/// The four tabs. Each keeps its place while another is open.
class const Shell({super.key}) extends StatefulWidget {
  @override
  State<Shell> createState() => _ShellState();
}

class _ShellState extends State<Shell> {
  int _tab = 0;

  @override
  Widget build(BuildContext context) {
    final waiting = Core.of(context).messages.fold(0, (sum, row) => sum + row.mentions);
    return Scaffold(
      body: IndexedStack(
        index: _tab,
        children: const [ChannelsTab(), MessagesTab(), ActivityTab(), YouTab()],
      ),
      bottomNavigationBar: DecoratedBox(
        position: .foreground,
        decoration: BoxDecoration(
          border: Border(top: BorderSide(color: ColorScheme.of(context).outlineVariant)),
        ),
        child: NavigationBar(
          selectedIndex: _tab,
          onDestinationSelected: (tab) => setState(() => _tab = tab),
          destinations: [
            const NavigationDestination(
              icon: Icon(Icons.home_outlined),
              selectedIcon: Icon(Icons.home),
              label: 'Home',
            ),
            NavigationDestination(
              icon: Badge.count(
                count: waiting,
                isLabelVisible: waiting > 0,
                child: const Icon(Icons.chat_bubble_outline),
              ),
              selectedIcon: Badge.count(
                count: waiting,
                isLabelVisible: waiting > 0,
                child: const Icon(Icons.chat_bubble),
              ),
              label: 'Messages',
            ),
            const NavigationDestination(
              icon: Icon(Icons.notifications_none),
              selectedIcon: Icon(Icons.notifications),
              label: 'Activity',
            ),
            const NavigationDestination(
              icon: Icon(Icons.person_outline),
              selectedIcon: Icon(Icons.person),
              label: 'You',
            ),
          ],
        ),
      ),
    );
  }
}

/// The team's channels under the user's own categories.
class const ChannelsTab({super.key}) extends StatefulWidget {
  @override
  State<ChannelsTab> createState() => _ChannelsTabState();
}

class _ChannelsTabState extends State<ChannelsTab> {
  final _collapsed = <String>{};
  String _filter = '';

  bool _shows(ChannelSection section, ChannelRow row) => _filter.isEmpty
      // A closed category still shows what is unread, as in Mattermost.
      ? !_collapsed.contains(section.id) || row.unread || row.mentions > 0
      : row.name.toLowerCase().contains(_filter);

  @override
  Widget build(BuildContext context) {
    final sections = [
      for (final section in Core.of(context).sections)
        (section, section.channels.where((row) => _shows(section, row)).toList()),
    ];
    return Scaffold(
      appBar: AppBar(title: const TeamTitle()),
      body: CustomScrollView(
        keyboardDismissBehavior: .onDrag,
        slivers: [
          SliverPadding(
            padding: const .fromLTRB(16, 4, 16, 8),
            sliver: SliverToBoxAdapter(
              child: TextField(
                onChanged: (text) => setState(() => _filter = text.trim().toLowerCase()),
                textInputAction: .search,
                autocorrect: false,
                decoration: const InputDecoration(
                  hintText: 'Find a channel',
                  prefixIcon: Padding(
                    padding: .only(left: 12, right: 4),
                    child: Icon(Icons.search, size: 20),
                  ),
                  prefixIconConstraints: BoxConstraints(),
                  contentPadding: .symmetric(vertical: 11),
                  border: OutlineInputBorder(borderRadius: .all(.circular(10)), borderSide: .none),
                ),
              ),
            ),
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
          if (_filter.isNotEmpty && sections.every((section) => section.$2.isEmpty))
            const SliverToBoxAdapter(child: EmptyNote('No channel has that name.')),
          const SliverPadding(padding: .only(bottom: 16)),
        ],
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
    final title = Row(
      mainAxisSize: .min,
      spacing: 10,
      children: [
        ExcludeSemantics(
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
        Flexible(
          child: Text(team.name, overflow: .ellipsis, style: TextTheme.of(context).titleLarge),
        ),
        if (core.teams.length > 1) Icon(Icons.expand_more, color: colors.onSurfaceVariant),
      ],
    );
    if (core.teams.length < 2) return title;
    return MenuAnchor(
      menuChildren: [
        for (final other in core.teams)
          MenuItemButton(
            onPressed: () => rust.showTeam(teamId: other.id),
            leadingIcon: Icon(other.id == team.id ? Icons.check : null),
            trailingIcon: other.mentions > 0 ? MentionBadge(other.mentions) : null,
            child: Text(other.name, style: TextStyle(fontWeight: other.unread ? .w600 : .w400)),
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
            // The arrow's own margin makes up the rest on the right.
            padding: const .fromLTRB(16, 8, 12, 0),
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
                  child: Icon(Icons.expand_more, size: 18, color: colors.onSurfaceVariant),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

void _open(BuildContext context, ChannelRow row) =>
    Navigator.push(context, MaterialPageRoute<void>(builder: (_) => Conversation(channel: row)));

class const ChannelTile(final ChannelRow row, {super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    final strong = row.unread || row.mentions > 0;
    final color = strong ? colors.onSurface : colors.onSurfaceVariant;
    return Semantics(
      button: true,
      hint: strong ? 'Unread' : null,
      child: InkWell(
        onTap: () => _open(context, row),
        child: Opacity(
          opacity: row.muted ? .6 : 1,
          child: Container(
            constraints: const BoxConstraints(minHeight: 44),
            padding: const .symmetric(horizontal: 16, vertical: 4),
            child: Row(
              spacing: 12,
              children: [
                switch (row.kind) {
                  .public => Icon(Icons.tag, size: 20, color: color),
                  .private => Icon(Icons.lock_outline, size: 20, color: color),
                  .group => Icon(Icons.group_outlined, size: 20, color: color),
                  .direct => Avatar(userId: row.userId ?? '', name: row.name, size: 20),
                },
                Expanded(
                  child: Text(
                    row.name,
                    overflow: .ellipsis,
                    style: TextTheme.of(context).bodyLarge!
                        .copyWith(color: color, fontWeight: strong ? .w600 : .w400),
                  ),
                ),
                if (row.mentions > 0) MentionBadge(row.mentions),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

/// Direct and group messages, newest first.
class const MessagesTab({super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final rows = Core.of(context).messages;
    return Scaffold(
      appBar: AppBar(title: Text('Messages', style: TextTheme.of(context).headlineMedium)),
      body: rows.isEmpty
          ? const EmptyNote('No messages yet.')
          : ListView.builder(
              itemCount: rows.length,
              itemBuilder: (context, index) => MessageTile(rows[index]),
            ),
    );
  }
}

class const MessageTile(final ChannelRow row, {super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    final text = TextTheme.of(context);
    final strong = row.unread || row.mentions > 0;
    return Semantics(
      button: true,
      hint: strong ? 'Unread' : null,
      child: InkWell(
        onTap: () => _open(context, row),
        child: Padding(
          padding: const .symmetric(horizontal: 16, vertical: 10),
          child: Row(
            spacing: 12,
            children: [
              if (row.userId case final userId?)
                Avatar(userId: userId, name: row.name, size: 44)
              else
                CircleAvatar(
                  radius: 22,
                  backgroundColor: colors.surfaceContainer,
                  child: Icon(Icons.group_outlined, color: colors.onSurfaceVariant),
                ),
              Expanded(
                child: Text(
                  row.name,
                  overflow: .ellipsis,
                  style: text.bodyLarge!.copyWith(fontWeight: strong ? .w600 : .w400),
                ),
              ),
              if (row.lastPostAt > 0)
                ConstrainedBox(
                  constraints: const BoxConstraints(maxWidth: 140),
                  child: Text(
                    Moment(row.lastPostAt).short(context),
                    overflow: .ellipsis,
                    style: text.bodySmall!.copyWith(color: colors.onSurfaceVariant),
                  ),
                ),
              if (row.mentions > 0) MentionBadge(row.mentions),
            ],
          ),
        ),
      ),
    );
  }
}

/// Mentions and replies. The bridge does not send them yet.
class const ActivityTab({super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(title: Text('Activity', style: TextTheme.of(context).headlineMedium)),
    body: const EmptyNote('Mentions and replies will be listed here.'),
  );
}

class const YouTab({super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final me = Core.of(context).me;
    return Scaffold(
      appBar: AppBar(title: Text('You', style: TextTheme.of(context).headlineMedium)),
      body: me == null
          ? null
          : ListTile(
              leading: Avatar(userId: me.id, name: me.name, size: 44),
              title: Text(me.name),
              subtitle: Text('@${me.username}'),
            ),
    );
  }
}

class const EmptyNote(final String text, {super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Padding(
    padding: const .all(32),
    child: Text(
      text,
      textAlign: .center,
      style: TextTheme.of(context).bodyMedium!
          .copyWith(color: ColorScheme.of(context).onSurfaceVariant),
    ),
  );
}
