import 'package:material_ui/material_ui.dart';

import 'core.dart';
import 'src/rust/api/actions.dart' as rust;
import 'src/rust/api/rows.dart';

// Not a design. These two bare screens only show the bridge working, and are
// meant to be deleted when the real ones exist.

/// Every channel, as a plain list.
class PlaceholderHome extends StatelessWidget {
  const PlaceholderHome({super.key});

  @override
  Widget build(BuildContext context) {
    final core = Core.of(context);
    return Scaffold(
      appBar: AppBar(title: Text(core.me?.name ?? 'Matty')),
      body: ListView(
        children: [
          for (final section in core.sections)
            for (final channel in section.channels)
              ListTile(
                title: Text(channel.name),
                subtitle: Text(section.title),
                trailing: channel.unread ? const Icon(Icons.circle, size: 10) : null,
                onTap: () => Navigator.push(
                  context,
                  MaterialPageRoute<void>(builder: (_) => PlaceholderChannel(channel: channel)),
                ),
              ),
        ],
      ),
    );
  }
}

/// A channel's messages as plain text, and a field to send one.
class PlaceholderChannel extends StatefulWidget {
  const PlaceholderChannel({super.key, required this.channel});

  final ChannelRow channel;

  @override
  State<PlaceholderChannel> createState() => _PlaceholderChannelState();
}

class _PlaceholderChannelState extends State<PlaceholderChannel> {
  final _text = TextEditingController();

  @override
  void initState() {
    super.initState();
    rust.openChannel(channelId: widget.channel.id);
  }

  @override
  void dispose() {
    rust.closeChannel(channelId: widget.channel.id);
    _text.dispose();
    super.dispose();
  }

  void _send() {
    if (_text.text.trim().isEmpty) return;
    rust.sendMessage(channelId: widget.channel.id, rootId: '', message: _text.text);
    _text.clear();
  }

  @override
  Widget build(BuildContext context) {
    final posts = Core.of(context).channels[widget.channel.id] ?? const [];
    return Scaffold(
      appBar: AppBar(title: Text(widget.channel.name)),
      body: SafeArea(
        child: Column(
          children: [
            Expanded(
              // Reversed, so it opens at the newest message and stays there.
              child: ListView.builder(
                reverse: true,
                itemCount: posts.length,
                itemBuilder: (context, index) {
                  final post = posts[posts.length - 1 - index];
                  return ListTile(title: Text(post.author), subtitle: Text(_plain(post.blocks)));
                },
              ),
            ),
            Padding(
              padding: const EdgeInsets.all(8),
              child: Row(
                children: [
                  Expanded(
                    child: TextField(
                      controller: _text,
                      onSubmitted: (_) => _send(),
                      decoration: const InputDecoration(hintText: 'Message'),
                    ),
                  ),
                  IconButton(tooltip: 'Send', onPressed: _send, icon: const Icon(Icons.send)),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}

/// A message without its formatting.
String _plain(List<RichBlock> blocks) {
  String text(List<Span> spans) => spans.map((span) => span.text).join();
  return [
    for (final block in blocks)
      switch (block) {
        RichBlock_Paragraph() => text(block.spans),
        RichBlock_Heading() => text(block.spans),
        RichBlock_Code() => block.code,
        RichBlock_Quote() => _plain(block.blocks),
        RichBlock_ListItem() => '${block.marker} ${text(block.spans)}',
        RichBlock_Table() => block.rows.map((row) => row.join(' | ')).join('\n'),
        RichBlock_Rule() => '',
      },
  ].join('\n');
}
