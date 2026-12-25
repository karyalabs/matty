import 'dart:async';

import 'package:material_ui/material_ui.dart';

import 'channels.dart';
import 'core.dart';
import 'lists.dart';
import 'sign_in.dart';
import 'src/rust/api/commands.dart' as rust;
import 'src/rust/api/rows.dart';

/// The most commands that show without scrolling.
const _whole = 5;

/// The slash commands of a channel or a thread: those to choose from while one
/// is typed, and the one the server runs.
class Commands extends ChangeNotifier {
  Commands(this._core, this._channel, this._rootId, {required this.onTaken}) {
    _workspace = _core.workspace;
    _events = _core.commands.stream.listen(_take);
  }

  final MattyCore _core;
  final ChannelRow _channel;
  final String _rootId;

  /// Told the line the server took, and a link to follow or nothing.
  final void Function(String line, String goto) onTaken;

  late final StreamSubscription<CoreEvent> _events;

  /// The workspace this is in. Another can open while the screen closes.
  late final int _workspace;

  /// What goes with the text in the box.
  List<rust.CommandRow> rows = const [];
  String? _text;

  /// The line the server runs or refused, and why it did.
  String _line = '';
  bool running = false;
  String? problem;

  /// Told with every change of the text, and null when the user leaves the box.
  void typed(String? text) {
    if (text == _text) return;
    _text = text;
    final isCommand = text != null && text.startsWith('/') && _core.workspace == _workspace;
    if (!isCommand && rows.isEmpty && problem == null) return;
    if (text != null && text.trim() != _line) problem = null;
    rows = isCommand
        ? rust.commandsFor(channelId: _channel.id, rootId: _rootId, text: text)
        : const [];
    notifyListeners();
  }

  void _take(CoreEvent event) {
    switch (event) {
      case CoreEvent_Commands(:final channelId, :final rootId)
          when channelId == _channel.id && rootId == _rootId && event.text == _text:
        rows = _joined(event.rows);
        notifyListeners();
      case CoreEvent_CommandRan(:final channelId, :final rootId)
          when channelId == _channel.id && rootId == _rootId && running:
        running = false;
        problem = event.problem;
        notifyListeners();
        if (problem == null) onTaken(_line, event.goto);
      case _:
        break;
    }
  }

  /// Those the server adds go where they move none that is already there: above
  /// them while there is room, and the rest below.
  List<rust.CommandRow> _joined(List<rust.CommandRow> now) {
    final before = {for (final row in rows) row.line};
    final kept = now.where((row) => before.contains(row.line));
    final added = now.where((row) => !before.contains(row.line));
    final room = (_whole - kept.length).clamp(0, _whole);
    return [...added.take(room), ...kept, ...added.skip(room)];
  }

  /// Does what a line says: a message goes to [post], and a command runs.
  /// False when it has to stay in the box until the server has taken it.
  bool send(BuildContext context, String text, ValueChanged<String> post) {
    void open(Widget screen) =>
        unawaited(Navigator.push(context, MaterialPageRoute<void>(builder: (_) => screen)));
    final step = rust.sendLine(channelId: _channel.id, rootId: _rootId, text: text);
    if (step case rust.SendStep_Message(:final text)) {
      post(text);
      return true;
    }
    if (step is rust.SendStep_Wait) {
      _line = text.trim();
      running = true;
      problem = null;
      rows = const [];
      notifyListeners();
      return false;
    }
    _core.saveDraft(_channel.id, _rootId, '');
    switch (step) {
      case rust.SendStep_Done(:final said):
        ScaffoldMessenger.of(context)
          ..hideCurrentSnackBar()
          ..showSnackBar(SnackBar(content: Text(said)));
      case rust.SendStep_Search(:final terms):
        open(SearchScreen(terms));
      case rust.SendStep_Settings():
        _core.showTab(MattyCore.youTab);
        Navigator.popUntil(context, (route) => route.isFirst);
      case rust.SendStep_SignOut():
        unawaited(signOut(context));
      case rust.SendStep_Leave():
        unawaited(leaveChannel(context, _core.latest(_channel)));
      case rust.SendStep_EditChannel():
        open(EditChannelScreen(_core.latest(_channel)));
      case rust.SendStep_Message() || rust.SendStep_Wait():
        break;
    }
    return true;
  }

  @override
  void dispose() {
    _events.cancel();
    super.dispose();
  }
}

/// The commands to choose from, over the messages and right above the box.
class const CommandList(
  final List<rust.CommandRow> rows, {
  super.key,
  required final ValueChanged<String> onPick,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    if (rows.isEmpty) return const SizedBox.shrink();
    final colors = ColorScheme.of(context);
    final text = TextTheme.of(context);
    final quiet = text.bodySmall!.copyWith(color: colors.onSurfaceVariant);
    // All as high as one with two lines, so they stay where they are.
    final height = 12 + MediaQuery.textScalerOf(context).scale(40);
    return ConstrainedBox(
      constraints: BoxConstraints(maxHeight: height * _whole + 1),
      child: Material(
        color: colors.surface,
        shape: Border(top: BorderSide(color: colors.outlineVariant)),
        child: ListView.builder(
          // Another list starts at its top.
          key: ValueKey(rows.first.line),
          shrinkWrap: true,
          padding: .zero,
          itemExtent: height,
          itemCount: rows.length,
          itemBuilder: (context, index) {
            final rust.CommandRow(:line, :hint, :description) = rows[index];
            return MergeSemantics(
              child: Semantics(
                button: true,
                child: InkWell(
                  onTap: () => onPick(line),
                  child: Padding(
                    padding: const .symmetric(horizontal: 16),
                    child: Column(
                      mainAxisAlignment: .center,
                      crossAxisAlignment: .start,
                      children: [
                        Text.rich(
                          TextSpan(
                            text: line,
                            children: [if (hint.isNotEmpty) TextSpan(text: ' $hint', style: quiet)],
                          ),
                          maxLines: 1,
                          overflow: .ellipsis,
                          style: text.bodyLarge,
                        ),
                        if (description.isNotEmpty)
                          Text(description, maxLines: 1, overflow: .ellipsis, style: quiet),
                      ],
                    ),
                  ),
                ),
              ),
            );
          },
        ),
      ),
    );
  }
}
