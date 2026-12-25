import 'package:material_ui/material_ui.dart';

import 'core.dart';
import 'form.dart';
import 'parts.dart';
import 'src/rust/api/choices.dart' as rust;
import 'src/rust/api/choices.dart' show Noted;

/// Opens the user's private note on something.
void openNote(BuildContext context, Noted what, String id, {required String hint}) =>
    Navigator.push(
      context,
      MaterialPageRoute<void>(builder: (_) => NoteScreen(what, id, hint: hint)),
    );

/// The user's private note on something. Saved empty, it is gone.
class const NoteScreen(final Noted what, final String id, {super.key, required final String hint})
    extends StatefulWidget {
  @override
  State<NoteScreen> createState() => _NoteScreenState();
}

class _NoteScreenState extends State<NoteScreen> with ForAccount {
  static final _longest = rust.longestNote();
  late final _note = TextEditingController(
    text: rust.noteOn(what: widget.what, id: widget.id),
  );

  @override
  void dispose() {
    _note.dispose();
    super.dispose();
  }

  bool get _tooLong => _note.text.trim().characters.length > _longest;

  void _save() {
    if (_tooLong || !mayGo('Write it again.')) return;
    rust.setNote(account: account, what: widget.what, id: widget.id, note: _note.text);
    Navigator.pop(context);
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: _note,
    builder: (context, _) => Screen(
      appBar: AppBar(
        titleSpacing: 0,
        title: const Text('Private note'),
        bottom: const BarLine(),
        actions: [BarButton('Save', onPressed: _tooLong ? null : _save)],
      ),
      body: ListView(
        padding: const .all(16),
        children: [
          LabeledField(
            label: 'Note',
            controller: _note,
            hint: widget.hint,
            autofocus: true,
            sentences: true,
            action: .done,
            problem: _tooLong ? 'Use at most $_longest characters.' : null,
            note: 'Only you can see it, on all your devices.',
            onSubmitted: _save,
          ),
        ],
      ),
    ),
  );
}
