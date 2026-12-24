import 'package:material_ui/material_ui.dart';

import 'core.dart';
import 'parts.dart';
import 'src/rust/api/actions.dart' as rust;
import 'src/rust/api/rows.dart';

/// Asks for an emoji.
Future<EmojiChoice?> pickEmoji(BuildContext context) => showModalBottomSheet<EmojiChoice>(
  context: context,
  isScrollControlled: true,
  useSafeArea: true,
  showDragHandle: true,
  sheetAnimationStyle: MediaQuery.reduceMotionOf(context) ? .noAnimation : null,
  builder: (_) => const EmojiPicker(),
);

class const EmojiPicker({super.key}) extends StatefulWidget {
  @override
  State<EmojiPicker> createState() => _EmojiPickerState();
}

class _EmojiPickerState extends State<EmojiPicker> {
  final _all = rust.emojiChoices();
  String _filter = '';

  @override
  Widget build(BuildContext context) {
    final found = _all.where((choice) => choice.words.contains(_filter)).toList();
    return FractionallySizedBox(
      heightFactor: .7,
      child: Padding(
        padding: .only(bottom: MediaQuery.viewInsetsOf(context).bottom),
        child: Column(
          children: [
            SearchBox(
              'Search emoji',
              onChanged: (text) => setState(() => _filter = text.toLowerCase()),
            ),
            Expanded(
              child: found.isEmpty
                  ? const EmptyNote('No emoji has that name.')
                  : GridView.builder(
                      padding: const .symmetric(horizontal: 12),
                      keyboardDismissBehavior: .onDrag,
                      gridDelegate: const SliverGridDelegateWithMaxCrossAxisExtent(
                        maxCrossAxisExtent: 56,
                        mainAxisExtent: 48,
                      ),
                      itemCount: found.length,
                      itemBuilder: (context, index) {
                        final choice = found[index];
                        return Semantics(
                          button: true,
                          label: choice.name.replaceAll('_', ' '),
                          excludeSemantics: true,
                          onTap: () => Navigator.pop(context, choice),
                          child: InkResponse(
                            onTap: () => Navigator.pop(context, choice),
                            child: Center(
                              child: EmojiGlyph(name: choice.name, emoji: choice.emoji, size: 28),
                            ),
                          ),
                        );
                      },
                    ),
            ),
          ],
        ),
      ),
    );
  }
}

/// One emoji: a character, or the picture of a server's own.
class const EmojiGlyph({
  super.key,
  required final String name,
  required final String emoji,
  required final double size,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => switch (Core.of(context).customEmoji[name]) {
    final picture? when emoji.isEmpty => Image.memory(
      picture,
      width: size,
      height: size,
      semanticLabel: name.replaceAll('_', ' '),
    ),
    _ => Text(
      emoji.isEmpty ? ':$name:' : emoji,
      textScaler: .noScaling,
      style: TextStyle(fontSize: size, height: 1.2),
    ),
  };
}
