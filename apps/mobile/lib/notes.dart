import 'package:material_ui/material_ui.dart';

import 'core.dart';
import 'form.dart';
import 'parts.dart';
import 'src/rust/api/choices.dart' as rust;
import 'src/rust/api/choices.dart' show Noted;
import 'src/rust/api/rows.dart';

/// Opens the user's own name for a channel or a conversation. Saved empty, the
/// real one is back.
void openOwnName(BuildContext context, ChannelRow channel) => openScreen(
  context,
  _OnlyMineScreen(
    title: 'Rename for me',
    label: 'Your name for it',
    about: 'Only you see it, on all your devices. Leave it empty to use the real name.',
    hint: channel.realName,
    now: channel.name == channel.realName ? null : channel.name,
    longest: rust.longestOwnName(),
    again: 'Name it again.',
    send: (account, name) => rust.nameChannel(account: account, channelId: channel.id, name: name),
  ),
);

/// Opens the user's private note on something. Saved empty, it is gone.
void openNote(BuildContext context, Noted what, String id, {required String hint}) => openScreen(
  context,
  _OnlyMineScreen(
    title: 'Private note',
    label: 'Note',
    about: 'Only you can see it, on all your devices.',
    hint: hint,
    now: rust.noteOn(what: what, id: id),
    longest: rust.longestNote(),
    again: 'Write it again.',
    send: (account, note) => rust.setNote(account: account, what: what, id: id, note: note),
  ),
);

/// One text that only the user sees.
class const _OnlyMineScreen({
  required final String title,
  required final String label,
  required final String about,
  required final String hint,
  required final String? now,
  required final int longest,
  required final String again,
  required final void Function(String account, String text) send,
}) extends StatefulWidget {
  @override
  State<_OnlyMineScreen> createState() => _OnlyMineScreenState();
}

class _OnlyMineScreenState extends State<_OnlyMineScreen> with Owns, ForAccount {
  late final _text = field(widget.now);

  bool get _tooLong => _text.text.trim().characters.length > widget.longest;

  void _save() {
    if (_tooLong || !mayGo(widget.again)) return;
    widget.send(account, _text.text);
    Navigator.pop(context);
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: _text,
    builder: (context, _) => Screen(
      appBar: topBar(
        widget.title,
        actions: [BarButton('Save', onPressed: _tooLong ? null : _save)],
      ),
      body: ListView(
        padding: pagePadding(context),
        children: [
          LabeledField(
            label: widget.label,
            controller: _text,
            hint: widget.hint,
            autofocus: true,
            sentences: true,
            action: .done,
            problem: _tooLong ? 'Use at most ${widget.longest} characters.' : null,
            note: widget.about,
            onSubmitted: _save,
          ),
        ],
      ),
    ),
  );
}
