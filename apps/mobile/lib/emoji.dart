import 'package:material_ui/material_ui.dart';

import 'core.dart';
import 'parts.dart';
import 'src/rust/api/actions.dart' as rust;

/// Asks for an emoji and answers with its Mattermost name.
Future<String?> pickEmoji(BuildContext context) => showModalBottomSheet<String>(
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
    final pictures = Core.of(context).customEmoji;
    final found = _all.where((choice) => choice.words.contains(_filter)).toList();
    return FractionallySizedBox(
      heightFactor: .7,
      child: Padding(
        padding: .only(bottom: MediaQuery.viewInsetsOf(context).bottom),
        child: Column(
          children: [
            SearchBox('Search emoji', onChanged: (text) => setState(() => _filter = text)),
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
                        final picture = pictures[choice.name];
                        return Semantics(
                          button: true,
                          label: choice.name.replaceAll('_', ' '),
                          excludeSemantics: true,
                          onTap: () => Navigator.pop(context, choice.name),
                          child: InkResponse(
                            onTap: () => Navigator.pop(context, choice.name),
                            child: Center(
                              child: picture != null
                                  ? Image.memory(picture, width: 28, height: 28)
                                  : Text(
                                      choice.emoji,
                                      textScaler: .noScaling,
                                      style: const TextStyle(fontSize: 28, height: 1.2),
                                    ),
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
