import 'package:flutter/foundation.dart' show Unicode;
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

/// The letters of Hebrew, Arabic and what else is written from the right.
final _fromRight = RegExp(
  r'[\u{590}-\u{8ff}\u{fb1d}-\u{fdff}\u{fe70}-\u{fefc}\u{10800}-\u{10fff}\u{1e800}-\u{1efff}]',
  unicode: true,
);

/// A letter, or a mark that stands for one from either side.
final _letter = RegExp(
  // The lint does not know Unicode properties.
  // ignore: valid_regexps
  r'\p{L}|[\u200e\u200f]',
  unicode: true,
);

/// Which way [text] reads, by its first letter, as browsers, Mattermost and
/// the desktop app have it. Null without any letter: it goes with what is
/// around it.
TextDirection? directionOf(String text) => switch (_letter.firstMatch(text)?[0]) {
  null => null,
  final first => first == Unicode.RLM || _fromRight.hasMatch(first) ? .rtl : .ltr,
};

/// [text] with marks that keep its order to itself, for a name or a message in
/// a line of other words. Without them its signs and digits would go to the
/// wrong end of it, or the words around it would. Text that is only written
/// from the left, in an app that is too, needs none.
String isolated(String text) => reachesRight(text) ? alone(text) : text;

/// Whether some of [text] is written from the right.
bool reachesRight(String text) => _fromRight.hasMatch(text);

/// [text] with those marks, whatever is in it.
String alone(String text) => '${Unicode.FSI}$text${Unicode.PDI}';

/// The same for code, which starts at the left whatever it is about.
String aloneAsCode(String text) => '${Unicode.LRI}$text${Unicode.PDI}';

/// The one line a list has of a message, which can begin with who wrote it.
String isolatedLine(String line) {
  final at = line.indexOf(': ') + 2;
  return at < 2 ? isolated(line) : isolated(line.substring(0, at) + isolated(line.substring(at)));
}

/// Around a box to type in: tells [builder] which way the text in it reads.
///
/// A [name] is what a screen reader calls the box once something is written in
/// it. Until then it reads the hint, which is gone after that.
class const Written(
  final TextEditingController text, {
  super.key,
  final String? name,
  required final Widget Function(TextDirection? direction) builder,
}) extends StatefulWidget {
  @override
  State<Written> createState() => _WrittenState();
}

class _WrittenState extends State<Written> {
  late (TextDirection?, bool) _now = _look();

  (TextDirection?, bool) _look() => (directionOf(widget.text.text), widget.text.text.isEmpty);

  @override
  void initState() {
    super.initState();
    widget.text.addListener(_follow);
  }

  @override
  void didUpdateWidget(Written old) {
    super.didUpdateWidget(old);
    if (old.text == widget.text) return;
    old.text.removeListener(_follow);
    widget.text.addListener(_follow);
    _now = _look();
  }

  @override
  void dispose() {
    widget.text.removeListener(_follow);
    super.dispose();
  }

  void _follow() {
    final now = _look();
    if (now != _now) setState(() => _now = now);
  }

  @override
  Widget build(BuildContext context) {
    final (direction, empty) = _now;
    final box = widget.builder(direction);
    // A form names its boxes itself, and only what is closest to one counts.
    if (widget.name == null) return box;
    return Semantics(container: true, label: empty ? null : widget.name, child: box);
  }
}

/// Lets only digits into a box, from any keyboard: those of an Arabic, a
/// Persian or a Japanese one become the digits a server knows.
class const DigitsFormatter() extends TextInputFormatter {
  /// Where they start in Unicode: Arabic, Persian, Hindi, Bengali, and wide.
  static const _zeros = [0x660, 0x6f0, 0x966, 0x9e6, 0xff10];

  static final _other = RegExp('[^0-9]');

  static int _plain(int unit) {
    for (final zero in _zeros) {
      if (unit >= zero && unit < zero + 10) return unit - zero + 0x30;
    }
    return unit;
  }

  @override
  TextEditingValue formatEditUpdate(TextEditingValue oldValue, TextEditingValue newValue) =>
      FilteringTextInputFormatter.deny(_other).formatEditUpdate(
        oldValue,
        // One for one, so the cursor stays where it is.
        newValue.copyWith(text: String.fromCharCodes(newValue.text.codeUnits.map(_plain))),
      );
}
