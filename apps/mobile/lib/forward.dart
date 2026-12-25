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
class const ForwardPlaceScreen(final String postId, {super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => PlaceScreen(
    title: 'Forward to',
    onPick: (name, channel) async {
      final sent = await Navigator.push<bool>(
        context,
        MaterialPageRoute(
          builder: (_) => ForwardScreen(postId, name: name, channel: channel),
        ),
      );
      if (sent == true && context.mounted) Navigator.pop(context);
    },
  );
}

/// Picks a channel or a person.
class const PlaceScreen({
  super.key,
  required final String title,

  /// Told what the place is called, and how to get it: the server may have to
  /// make it.
  required final void Function(String name, Future<ChannelRow?> Function(BuildContext) channel)
  onPick,

  /// What goes there is not ready yet.
  final bool busy = false,
}) extends StatefulWidget {
  @override
  State<PlaceScreen> createState() => _PlaceScreenState();
}

class _PlaceScreenState extends State<PlaceScreen> {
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

  @override
  Widget build(BuildContext context) {
    final channels = _channels.where((row) => row.name.toLowerCase().contains(_filter)).toList();
    final known = {for (final channel in _channels) ?channel.userId};
    // Those the user has not written with yet.
    final people = _filter.isEmpty
        ? const <PersonRow>[]
        : Core.of(context).people
              .where((person) => !known.contains(person.id) && person.matches(_filter))
              .toList();
    return Scaffold(
      appBar: AppBar(
        titleSpacing: 0,
        title: Text(widget.title),
        actions: [
          if (widget.busy)
            const Padding(
              padding: .symmetric(horizontal: 16),
              child: SizedBox.square(
                dimension: 20,
                child: CircularProgressIndicator.adaptive(semanticsLabel: 'Opening'),
              ),
            ),
        ],
      ),
      body: Column(
        children: [
          SearchBox(
            'Search channels and people',
            onChanged: (text) => setState(() => _filter = text.toLowerCase()),
          ),
          Expanded(
            child: channels.isEmpty && people.isEmpty
                ? const EmptyNote('No channel or person has that name.')
                : ListView.builder(
                    keyboardDismissBehavior: .onDrag,
                    itemCount: channels.length + people.length,
                    itemBuilder: (context, index) {
                      if (index >= channels.length) {
                        final person = people[index - channels.length];
                        return PersonTile(
                          person,
                          onTap: () => widget.onPick(
                            person.name,
                            (context) => directWith(context, person.id),
                          ),
                        );
                      }
                      final channel = channels[index];
                      return _PlaceTile(
                        channel,
                        onTap: () => widget.onPick(channel.name, (_) async => channel),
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

  /// The workspace the message is in.
  late final int _workspace;

  @override
  void initState() {
    super.initState();
    _workspace = Core.read(context).workspace;
  }

  @override
  void dispose() {
    _comment.dispose();
    super.dispose();
  }

  Future<void> _send() async {
    final core = Core.read(context);
    setState(() => _sending = true);
    final stays = core.workspace == _workspace;
    final channel = stays ? await widget.channel(context) : null;
    if (core.workspace != _workspace) core.moved('Forward it again.');
    if (!mounted) return;
    if (channel == null || core.workspace != _workspace) return setState(() => _sending = false);
    rust.forwardMessage(
      account: core.account,
      postId: widget.postId,
      channelId: channel.id,
      comment: _comment.text,
    );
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
