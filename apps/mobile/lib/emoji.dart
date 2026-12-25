import 'package:material_ui/material_ui.dart';

import 'core.dart';
import 'parts.dart';
import 'src/rust/api/actions.dart' as rust;
import 'src/rust/api/rows.dart';

/// Asks for an emoji.
Future<EmojiChoice?> pickEmoji(BuildContext context) async {
  final core = Core.read(context);
  final choice = await showModalBottomSheet<EmojiChoice>(
    context: context,
    isScrollControlled: true,
    useSafeArea: true,
    showDragHandle: true,
    sheetAnimationStyle: MediaQuery.reduceMotionOf(context) ? .noAnimation : null,
    builder: (_) => const EmojiPicker(),
  );
  if (choice != null) core.countEmoji(choice.name);
  return choice;
}

class const EmojiPicker({super.key}) extends StatefulWidget {
  @override
  State<EmojiPicker> createState() => _EmojiPickerState();
}

class _EmojiPickerState extends State<EmojiPicker> {
  final _all = rust.emojiChoices();
  String _filter = '';

  /// Two rows of them on most phones. One that was deleted since is left out.
  late final _used = Core.read(context).usedEmoji
      .map((name) => _all.where((choice) => choice.name == name).firstOrNull)
      .nonNulls
      .take(14)
      .toList();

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
                  : CustomScrollView(
                      keyboardDismissBehavior: .onDrag,
                      slivers: [
                        if (_filter.isEmpty && _used.isNotEmpty) ...[
                          _title('Frequently used'),
                          _grid(_used),
                          _title('All emoji'),
                        ],
                        _grid(found),
                        SliverPadding(padding: .only(bottom: MediaQuery.paddingOf(context).bottom)),
                      ],
                    ),
            ),
          ],
        ),
      ),
    );
  }

  Widget _title(String text) => SliverPadding(
    padding: const .fromLTRB(16, 8, 16, 4),
    sliver: SliverToBoxAdapter(
      child: Text(
        text,
        style: TextTheme.of(context).labelLarge!
            .copyWith(color: ColorScheme.of(context).onSurfaceVariant),
      ),
    ),
  );

  Widget _grid(List<EmojiChoice> choices) => SliverPadding(
    padding: const .symmetric(horizontal: 12),
    sliver: SliverGrid.builder(
      gridDelegate: const SliverGridDelegateWithMaxCrossAxisExtent(
        maxCrossAxisExtent: 56,
        mainAxisExtent: 48,
      ),
      itemCount: choices.length,
      itemBuilder: (context, index) {
        final choice = choices[index];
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
  );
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
