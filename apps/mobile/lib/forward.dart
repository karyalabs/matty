import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'channels.dart';
import 'core.dart';
import 'form.dart';
import 'lists.dart';
import 'parts.dart';
import 'src/rust/api/actions.dart' as rust;
import 'src/rust/api/rows.dart';

/// Asks where a message goes and for a comment, and sends it there. One that
/// is not public can only go back to where it is.
Future<void> forwardMessage(BuildContext context, String postId) => Navigator.push(
  context,
  MaterialPageRoute<void>(
    builder: (_) => switch (rust.forwardHome(postId: postId)) {
      final home? => ForwardScreen(
        postId,
        name: home.channel.name,
        about: home.reason,
        channel: (_) async => home.channel,
      ),
      null => ForwardPlaceScreen(postId),
    },
  ),
);

/// Picks a channel or a person to forward a message to.
class const ForwardPlaceScreen(final String postId, {super.key}) extends StatefulWidget {
  @override
  State<ForwardPlaceScreen> createState() => _ForwardPlaceScreenState();
}

class _ForwardPlaceScreenState extends State<ForwardPlaceScreen> {
  /// As they were when the screen opened, so that no row moves.
  late final List<ChannelRow> _channels;
  String _filter = '';

  @override
  void initState() {
    super.initState();
    final core = Core.read(context);
    final all = {
      for (final channel
          in core.sections.expand((section) => section.channels).followedBy(core.messages))
        channel.id: channel,
    };
    _channels = all.values.toList()..sort((a, b) => b.lastPostAt.compareTo(a.lastPostAt));
    rust.loadPeople();
  }

  Future<void> _pick(String name, Future<ChannelRow?> Function(BuildContext) channel) async {
    final sent = await Navigator.push<bool>(
      context,
      MaterialPageRoute(
        builder: (_) => ForwardScreen(widget.postId, name: name, channel: channel),
      ),
    );
    if (sent == true && mounted) Navigator.pop(context);
  }

  @override
  Widget build(BuildContext context) {
    final channels = _channels.where((row) => row.name.toLowerCase().contains(_filter)).toList();
    final known = {for (final channel in _channels) ?channel.userId};
    // Those the user has not written with yet.
    final everyone = Core.of(context).people;
    final people = _filter.isEmpty || everyone == null
        ? const <PersonRow>[]
        : everyone
              .where((person) => !known.contains(person.id) && person.matches(_filter))
              .toList();
    return Scaffold(
      appBar: AppBar(titleSpacing: 0, title: const Text('Forward to')),
      body: Column(
        children: [
          SearchBox(
            'Search channels and people',
            onChanged: (text) => setState(() => _filter = text.toLowerCase()),
          ),
          Expanded(
            child: channels.isEmpty && everyone == null
                ? const Center(child: CircularProgressIndicator.adaptive())
                : channels.isEmpty && people.isEmpty
                ? const EmptyNote('No channel or person has that name.')
                : ListView.builder(
                    keyboardDismissBehavior: .onDrag,
                    itemCount: channels.length + people.length,
                    itemBuilder: (context, index) {
                      if (index >= channels.length) {
                        final person = people[index - channels.length];
                        return PersonTile(
                          person,
                          onTap: () =>
                              _pick(person.name, (context) => directWith(context, person.id)),
                        );
                      }
                      final channel = channels[index];
                      return _PlaceTile(
                        channel,
                        onTap: () => _pick(channel.name, (_) async => channel),
                      );
                    },
                  ),
          ),
        ],
      ),
    );
  }
}

class const _PlaceTile(final ChannelRow channel, {required final VoidCallback onTap})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ChannelRow(:kind, :name, :userId, :presence) = channel;
    return ListTile(
      minTileHeight: 60,
      leading: userId != null
          ? PresenceAvatar(userId: userId, name: name, presence: presence, size: 40)
          : SizedBox.square(
              dimension: 40,
              child: Icon(switch (kind) {
                .private => LucideIcons.lock,
                .group => LucideIcons.users,
                _ => LucideIcons.hash,
              }, size: 20),
            ),
      title: Text(name, style: TextTheme.of(context).bodyLarge),
      onTap: onTap,
    );
  }
}

/// Asks for a comment and forwards a message.
class const ForwardScreen(
  final String postId, {
  super.key,

  /// What the place it goes to is called.
  required final String name,
  final String about = 'The message shows there as a quoted card, under your comment.',

  /// Gives the place, which the server may have to make.
  required final Future<ChannelRow?> Function(BuildContext) channel,
}) extends StatefulWidget {
  @override
  State<ForwardScreen> createState() => _ForwardScreenState();
}

class _ForwardScreenState extends State<ForwardScreen> {
  final _comment = TextEditingController();
  bool _sending = false;

  @override
  void dispose() {
    _comment.dispose();
    super.dispose();
  }

  Future<void> _send() async {
    setState(() => _sending = true);
    final core = Core.read(context);
    final workspace = core.workspace;
    final channel = await widget.channel(context);
    if (!mounted || core.workspace != workspace) return;
    if (channel == null) return setState(() => _sending = false);
    rust.forwardMessage(postId: widget.postId, channelId: channel.id, comment: _comment.text);
    ScaffoldMessenger.of(context)
        .showSnackBar(SnackBar(content: Text('Forwarded to ${widget.name}')));
    Navigator.pop(context, true);
  }

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(
      titleSpacing: 0,
      title: Text('Forward to ${widget.name}', overflow: .ellipsis),
      bottom: const BarLine(),
    ),
    body: ListView(
      keyboardDismissBehavior: .onDrag,
      padding: const .all(16),
      children: [
        LabeledField(
          label: 'Comment (optional)',
          controller: _comment,
          note: widget.about,
          long: true,
          sentences: true,
          autofocus: true,
        ),
        const SizedBox(height: 24),
        MainButton('Forward', busy: _sending, onPressed: _send),
      ],
    ),
  );
}
