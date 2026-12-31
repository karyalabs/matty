import 'dart:async';

import 'package:flutter/foundation.dart' show listEquals;
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart' hide Form, FormField;

import 'core.dart';
import 'form.dart';
import 'links.dart';
import 'message.dart';
import 'parts.dart';
import 'src/rust/api/integrations.dart';
import 'src/rust/api/rows.dart' show WordButton;

/// The buttons and menus at the end of an integration's card.
class const CardActions(final List<CardAction> actions, {super.key, required final String postId})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const .only(top: 4),
      child: Wrap(
        spacing: 8,
        runSpacing: 8,
        children: [
          for (final action in actions)
            ActionControl(action, key: ValueKey(action.id), postId: postId),
        ],
      ),
    );
  }
}

/// A button or a menu of the message [postId].
class const ActionControl(final CardAction action, {super.key, required final String postId})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final busy = Core.of(context).acting.containsKey((postId, action.id));
    final control = switch (action.menu) {
      final menu? => _CardMenu(action, menu, postId: postId, busy: busy),
      null => _CardButton(
        action,
        busy: busy,
        onPressed: () => unawaited(runAction(context, postId, action.id, query: action.query)),
      ),
    };
    // Or a tap on one that is off would be one on the message.
    return GestureDetector(excludeFromSemantics: true, onTap: () {}, child: control);
  }
}

/// Presses a button of a message and goes where its integration then sends the
/// user.
Future<void> runAction(
  BuildContext context,
  String postId,
  String actionId, {
  String? value,
  Map<String, String>? query,
}) async {
  final core = Core.read(context);
  final to = await core.runAction(postId, actionId, value: value, query: query);
  if (to != null && context.mounted) await followLink(context, to, disguise: null);
}

/// The message that what is in it belongs to, for the buttons in its text.
class const OfMessage(final String postId, {super.key, required super.child})
    extends InheritedWidget {
  static String? of(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<OfMessage>()?.postId;

  @override
  bool updateShouldNotify(OfMessage old) => old.postId != postId;
}

/// A button in a message's text.
class const InTextButton(
  final String name,
  final WordButton button, {
  super.key,
  required final String postId,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final id = (postId, button.id);
    final busy = Core.of(context).acting.containsKey(id);
    return OutlinedButton(
      onPressed: busy
          ? null
          : () => unawaited(runAction(context, postId, button.id, query: button.query)),
      style: OutlinedButton.styleFrom(
        // Seen 32 high and tapped 44, as the density takes 4 off both.
        minimumSize: const .new(44, 36),
        tapTargetSize: .padded,
        visualDensity: const VisualDensity(vertical: -1),
        padding: const .symmetric(horizontal: 12, vertical: 4),
        foregroundColor: ColorScheme.of(context).primary,
        textStyle: TextTheme.of(context).labelLarge,
      ),
      child: _Busy(busy, child: Text(name, maxLines: 1, overflow: .ellipsis)),
    );
  }
}

/// The line around a button that looks like [look].
Color edgeOf(ActionLook look, ColorScheme colors) => switch (look) {
  ActionLook_Good() => const Color(0xff2e9e5b),
  ActionLook_Warning() => const Color(0xffd08700),
  ActionLook_Danger() => colors.error,
  ActionLook_Color(:final rgb) => Color(0xff000000 | rgb),
  _ => colors.outlineVariant,
};

class const _CardButton(
  final CardAction action, {
  required final bool busy,
  required final VoidCallback onPressed,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    final press = action.off || busy ? null : onPressed;
    final label = _Busy(busy, child: Text(action.name));
    // An integration's own color goes around the button: text in it could be
    // too faint to read.
    final edge = edgeOf(action.look, colors);
    return switch (action.look) {
      ActionLook_Main() => FilledButton(onPressed: press, child: label),
      ActionLook_Danger() => OutlinedButton(
        onPressed: press,
        style: OutlinedButton.styleFrom(foregroundColor: colors.error),
        child: label,
      ),
      _ => OutlinedButton(
        onPressed: press,
        style: OutlinedButton.styleFrom(
          side: BorderSide(color: press == null ? colors.outlineVariant : edge),
        ),
        child: label,
      ),
    };
  }
}

/// Something with a spinner over it while it is busy. It keeps its size.
class const _Busy(final bool busy, {required final Widget child}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Stack(
    alignment: .center,
    children: [
      Opacity(opacity: busy ? 0 : 1, alwaysIncludeSemantics: true, child: child),
      if (busy)
        const SizedBox.square(
          dimension: 20,
          child: CircularProgressIndicator.adaptive(strokeWidth: 2, semanticsLabel: 'Sending'),
        ),
    ],
  );
}

class const _CardMenu(
  final CardAction action,
  final ChoiceList menu, {
  required final String postId,
  required final bool busy,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final core = Core.of(context);
    final id = (postId, action.id);
    // Until the integration changes the menu itself.
    final chosen = switch (core.picked[id]) {
      (final start, final choice) when listEquals(start, menu.start) => choice,
      _ => startOf(menu).firstOrNull,
    };
    Future<void> pick() async {
      final workspace = core.workspace;
      final picked = await choose(context, title: action.name, list: menu, chosen: [?chosen]);
      if (picked == null || picked.isEmpty || core.workspace != workspace) return;
      core.picked[id] = (menu.start, picked.first);
      if (!context.mounted) return;
      await runAction(context, postId, action.id, value: picked.first.value, query: action.query);
    }

    return Semantics(
      container: true,
      label: chosen == null ? null : action.name,
      child: OutlinedButton(
        onPressed: action.off || busy ? null : pick,
        child: _Busy(
          busy,
          child: Row(
            mainAxisSize: .min,
            spacing: 8,
            children: [
              Flexible(child: Text(chosen?.label ?? action.name, overflow: .ellipsis)),
              const Icon(LucideIcons.chevronDown, size: 16),
            ],
          ),
        ),
      ),
    );
  }
}

/// What a menu starts with.
List<Choice> startOf(ChoiceList list) {
  if (list.start.isEmpty) return const [];
  final choices = [...list.listed, ...choicesOf(source: list.source)];
  return [
    for (final value in list.start)
      choices.firstWhere(
        (choice) => choice.value == value,
        orElse: () => Choice(value: value, label: value),
      ),
  ];
}

/// Asks for one choice, or for as many as the user likes. A long list, or one
/// that grows as the user types, opens as a screen with a search box.
Future<List<Choice>?> choose(
  BuildContext context, {
  required String title,
  required ChoiceList list,
  required List<Choice> chosen,
  bool many = false,

  /// The user can go back to nothing.
  bool none = false,

  /// Asks the integration, and answers with what it has.
  Future<List<Choice>> Function(String typed)? lookUp,
}) async {
  final choices = switch (list.source) {
    .people || .channels => choicesOf(source: list.source),
    _ => list.listed,
  };
  if (!many && list.source == .listed && choices.length <= 8) {
    const nothing = Choice(value: '', label: 'None');
    final picked = await pickOne(
      context,
      title: title,
      chosen: chosen.firstOrNull,
      choices: [if (none) (nothing, 'None'), for (final choice in choices) (choice, choice.label)],
    );
    return switch (picked) {
      null => null,
      nothing => const [],
      final choice => [choice],
    };
  }
  return Navigator.push(
    context,
    MaterialPageRoute(
      builder: (_) => ChoiceScreen(
        title: title,
        choices: choices,
        chosen: chosen,
        many: many,
        none: none,
        lookUp: lookUp,
      ),
    ),
  );
}

/// A list to choose from, with a box to find something in it.
class const ChoiceScreen({
  super.key,
  required final String title,
  required final List<Choice> choices,
  required final List<Choice> chosen,
  required final bool many,
  required final bool none,
  required final Future<List<Choice>> Function(String typed)? lookUp,
}) extends StatefulWidget {
  @override
  State<ChoiceScreen> createState() => _ChoiceScreenState();
}

class _ChoiceScreenState extends State<ChoiceScreen> {
  late final _chosen = [...widget.chosen];
  String _typed = '';

  /// What the integration has for [_typed]. Null until it answers.
  List<Choice>? _found;
  Timer? _pause;

  @override
  void initState() {
    super.initState();
    _ask();
  }

  @override
  void dispose() {
    _pause?.cancel();
    super.dispose();
  }

  Future<void> _ask() async {
    final typed = _typed;
    final found = await widget.lookUp?.call(typed);
    if (mounted && found != null && typed == _typed) setState(() => _found = found);
  }

  void _type(String typed) {
    if (typed == _typed) return;
    setState(() => _typed = typed);
    if (widget.lookUp == null) return;
    _pause?.cancel();
    _pause = Timer(const Duration(milliseconds: 300), _ask);
  }

  void _pick(Choice choice) {
    if (!widget.many) return Navigator.pop(context, [choice]);
    setState(() {
      if (!_chosen.remove(choice)) _chosen.add(choice);
    });
  }

  @override
  Widget build(BuildContext context) {
    final typed = _typed.toLowerCase();
    final List<Choice>? choices = widget.lookUp != null
        ? _found
        : widget.choices.where((choice) => choice.label.toLowerCase().contains(typed)).toList();
    return Screen(
      appBar: AppBar(
        titleSpacing: 0,
        title: Text(widget.title),
        actions: [
          if (widget.many)
            BarButton('Done', onPressed: () => Navigator.pop(context, _chosen))
          else if (widget.none && _chosen.isNotEmpty)
            BarButton('Clear', onPressed: () => Navigator.pop(context, const <Choice>[])),
        ],
      ),
      body: Column(
        children: [
          SearchBox('Search', onChanged: _type),
          Expanded(
            child: switch (choices) {
              null => const Center(child: CircularProgressIndicator.adaptive()),
              [] => const EmptyNote('Nothing found.'),
              final choices => ListView.builder(
                keyboardDismissBehavior: .onDrag,
                padding: rowsPadding(context),
                itemCount: choices.length,
                itemBuilder: (context, index) {
                  final choice = choices[index];
                  final chosen = _chosen.contains(choice);
                  return PickRow(choice.label, chosen: chosen, onTap: () => _pick(choice));
                },
              ),
            },
          ),
        ],
      ),
    );
  }
}

/// The form an integration asks the user to fill in. It closes by itself once
/// the integration has taken it.
class const FormScreen(final Form form, {super.key}) extends StatefulWidget {
  @override
  State<FormScreen> createState() => _FormScreenState();
}

/// What is in a field.
class Answer(var FormField field) {
  final key = GlobalKey();
  late final text = TextEditingController(
    text: switch (field.kind) {
      FieldKind_Text(:final start) => start,
      _ => '',
    },
  );
  late bool checked = switch (field.kind) {
    FieldKind_Check(:final start) => start,
    _ => false,
  };
  late List<Choice> chosen = switch (field.kind) {
    FieldKind_Radio(:final list) ||
    FieldKind_Menu(:final list) ||
    FieldKind_Checks(:final list) => startOf(list),
    _ => const [],
  };

  /// The values chosen in each row.
  late List<List<String>> rows = switch (field.kind) {
    FieldKind_Matrix(:final rows) => [for (final row in rows) row.start],
    _ => const [],
  };

  /// What the clocks show then, in the time zone the field names. It is in UTC
  /// only because there every hour of every day exists.
  late DateTime? _at = switch (field.kind) {
    FieldKind_Day(:final start, :final withTime, :final zone) => _moment(
      start,
      withTime: withTime,
      zone: zone,
    ),
    _ => null,
  };

  /// The moment the integration set, until the user picks another. The clocks
  /// alone don't tell it on the night they are set back.
  late int? _set = switch (field.kind) {
    FieldKind_Day(:final start, withTime: true) when start.isNotEmpty => momentFrom(text: start),
    _ => null,
  };

  DateTime? get at => _at;

  set at(DateTime? value) {
    if (value == _at) return;
    _at = value;
    _set = null;
  }

  bool get isEmpty =>
      text.text.isEmpty &&
      !checked &&
      chosen.isEmpty &&
      rows.every((row) => row.isEmpty) &&
      at == null;

  bool _entered = false;

  /// Whether the user changed what the integration had. It is still theirs when
  /// the form comes again with the same in it.
  bool get isEntered {
    if (_entered) return true;
    final start = Answer(field);
    return _entered =
        text.text != start.text.text ||
        checked != start.checked ||
        at != start.at ||
        !listEquals(
          [for (final choice in chosen) choice.value],
          [for (final choice in start.chosen) choice.value],
        ) ||
        rows.indexed.any((row) => !listEquals(row.$2, start.rows[row.$1]));
  }

  /// Takes out what [next] no longer offers. False when nothing is left of it
  /// or it asks for something else.
  bool fit(FormField next) {
    switch ((field.kind, next.kind)) {
      case (FieldKind_Text(), FieldKind_Text()) || (FieldKind_Check(), FieldKind_Check()):
        return true;
      case (FieldKind_Day(:final zone, :final withTime), final FieldKind_Day next):
        return zone == next.zone && withTime == next.withTime;
      case (FieldKind_Radio(), FieldKind_Radio(:final list)) ||
              (FieldKind_Menu(), FieldKind_Menu(:final list)) ||
              (FieldKind_Checks(), FieldKind_Checks(:final list))
          when list.source == .listed:
        // It may call them something else now.
        final had = {for (final choice in chosen) choice.value};
        final left = [...list.listed.where((choice) => had.contains(choice.value))];
        if (left.isEmpty && chosen.isNotEmpty) return false;
        // Which of them to leave would be a guess.
        if (next.kind case FieldKind_Menu(many: false) when left.length > 1) return false;
        chosen = left;
        return true;
      case (FieldKind_Menu(:final list), FieldKind_Menu(list: final next, :final many)):
        return list.source == next.source && (many || chosen.length < 2);
      case (
        FieldKind_Matrix(rows: final had),
        FieldKind_Matrix(:final columns, :final many, rows: final next),
      ):
        final offered = {for (final column in columns) column.value};
        final before = {for (final (index, row) in had.indexed) row.value: rows[index]};
        rows = [
          for (final row in next)
            switch ([...?before[row.value]?.where(offered.contains)]) {
              final left when !many && left.length > 1 => const [],
              final left => left,
            },
        ];
        return true;
      default:
        return false;
    }
  }

  Filled get filled => Filled(
    name: field.name,
    value: switch (field.kind) {
      FieldKind_Text() => .text(text: text.text),
      FieldKind_Check() => .check(checked: checked),
      FieldKind_Radio() || FieldKind_Menu() || FieldKind_Checks() => .chosen(choices: chosen),
      FieldKind_Matrix() => .rows(rows: rows),
      // Neither is asked for.
      FieldKind_Section() || FieldKind_Button() || FieldKind_Unknown() => const .text(text: ''),
      FieldKind_Day(withTime: true, :final zone) => .time(
        at:
            _set ??
            switch (at) {
              final at? when zone.isNotEmpty => momentIn(
                zone: zone,
                clock: WallTime(day: _day(at), hour: at.hour, minute: at.minute),
              ),
              final at => at == null ? null : _here(at).millisecondsSinceEpoch,
            },
      ),
      FieldKind_Day() => .day(
        day: switch (at) {
          final at? => _day(at),
          null => null,
        },
      ),
    },
  );
}

Day _day(DateTime at) => Day(year: at.year, month: at.month, day: at.day);

/// The same day and time on this phone's own clocks, as the pickers take them.
DateTime _here(DateTime at) => DateTime(at.year, at.month, at.day, at.hour, at.minute);

/// What the clocks in [zone] show at [at], or the phone's when it is empty.
DateTime _clock(int at, String zone) {
  if (zone.isNotEmpty) {
    if (clockIn(zone: zone, at: at) case WallTime(:final day, :final hour, :final minute)) {
      return .utc(day.year, day.month, day.day, hour, minute);
    }
  }
  final here = DateTime.fromMillisecondsSinceEpoch(at);
  return .utc(here.year, here.month, here.day, here.hour, here.minute);
}

/// The clocks at the moment an integration means. A day without a time is at
/// noon.
DateTime? _moment(String text, {required bool withTime, required String zone}) {
  if (text.isEmpty) return null;
  if (withTime) {
    if (momentFrom(text: text) case final at?) return _clock(at, zone);
  }
  final day = dayFrom(text: text, today: _day(_clock(DateTime.now().millisecondsSinceEpoch, zone)));
  return day == null ? null : .utc(day.year, day.month, day.day, withTime ? 12 : 0);
}

/// The time closest to [at] of those [step] minutes apart, on the same day.
DateTime _onStep(DateTime at, int step) {
  final minutes = ((at.hour * 60 + at.minute) / step).round() * step;
  return .utc(at.year, at.month, at.day, 0, minutes < 24 * 60 ? minutes : minutes - step);
}

class _FormScreenState extends State<FormScreen> with ForAccount, FillsIn {
  late final _core = Core.read(context);
  final _scroll = ScrollController();
  late Form _form = widget.form;

  /// It was sent, or a field changed what it asks. The integration has not
  /// answered yet.
  bool _sent = false;
  bool _changing = false;

  /// The button it was sent with, of more than one.
  Choice? _pressed;
  late final StreamSubscription<(int, List<FormProblem>)> _refused;

  @override
  void initState() {
    super.initState();
    ask(_form.fields);
    _core.addListener(_follow);
    _refused = _core.formProblems.stream.listen((told) {
      final (number, wrong) = told;
      if (number != _form.number) return;
      setState(() {
        _sent = _changing = false;
        _pressed = opening = null;
      });
      // What was wrong still is when there is nothing new.
      if (wrong.isNotEmpty) show(wrong);
    });
  }

  @override
  void dispose() {
    _core.removeListener(_follow);
    _refused.cancel();
    _scroll.dispose();
    super.dispose();
  }

  /// Shows the next step, or closes when there is none.
  void _follow() {
    final form = _core.forms.elementAtOrNull(_form.depth);
    if (form == null) {
      final route = ModalRoute.of(context);
      if (route == null || !route.isActive) return;
      Navigator.of(context)
        ..popUntil((other) => other == route)
        ..pop();
      return;
    }
    unawaited(_openOver());
    if (form.number == _form.number) return;
    // A step that follows starts at its top. One that only changed stays.
    if (form.came == .opened) {
      if (_scroll.hasClients) _scroll.jumpTo(0);
      _sections.clear();
    }
    setState(() {
      _form = form;
      ask(form.fields, came: form.came);
      problems = const {};
      _sent = _changing = false;
      _pressed = opening = null;
    });
  }

  bool _covered = false;

  /// A button here can open another form over this one.
  Future<void> _openOver() async {
    final over = _core.forms.elementAtOrNull(_form.depth + 1);
    if (over == null || _covered) return;
    _covered = true;
    formCovered(account: account, number: _form.number, filled: filled);
    await Navigator.push(
      context,
      MaterialPageRoute<void>(fullscreenDialog: true, builder: (_) => FormScreen(over)),
    );
    _covered = false;
    // One that came while that one closed.
    if (mounted) unawaited(_openOver());
  }

  @override
  void press(FormField field) {
    FocusScope.of(context).unfocus();
    if (!mayGo('Open the form again.')) return;
    final waits = pressButton(
      account: account,
      number: _form.number,
      name: field.name,
      filled: filled,
    );
    if (waits) setState(() => opening = field.name);
  }

  /// Sends it with [choice], when it has more buttons than one.
  void _send([Choice? choice]) {
    FocusScope.of(context).unfocus();
    if (!mayGo('Open the form again.')) return;
    final wrong = sendForm(
      account: account,
      number: _form.number,
      filled: [
        ...filled,
        if (choice != null)
          Filled(
            name: _form.submitField,
            value: .chosen(choices: [choice]),
          ),
      ],
    );
    show(wrong);
    if (wrong.isEmpty) {
      setState(() {
        _sent = true;
        _pressed = choice;
      });
    }
  }

  @override
  void refresh(FormField field) {
    final waits = formChanged(
      account: account,
      number: _form.number,
      name: field.name,
      filled: filled,
    );
    if (waits) setState(() => _changing = true);
  }

  @override
  Future<List<Choice>> lookUp(FormField field, String typed) =>
      _core.lookUp(_form.number, field.name, typed, filled);

  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: _core.returning,
    builder: (context, returning, _) => _build(waits: _changing || returning == _form.number),
  );

  /// The form. It [waits] when it may be another one soon.
  Widget _build({required bool waits}) {
    final busy = _sent || waits || opening != null;
    return PopScope(
      onPopInvokedWithResult: (popped, _) {
        if (popped) _core.closeForm(_form.number);
      },
      child: Screen(
        appBar: AppBar(titleSpacing: 0, title: Text(_form.title), bottom: const BarLine()),
        body: SingleChildScrollView(
          controller: _scroll,
          keyboardDismissBehavior: .onDrag,
          padding: pagePadding(context),
          child: Column(
            crossAxisAlignment: .stretch,
            spacing: 16,
            children: [
              if (_form.introduction.isNotEmpty) Blocks(_form.introduction),
              fields(busy: busy),
              if (problems[''] case final problem?) Problem(problem),
              if (_form.submitChoices.isEmpty)
                MainButton(_form.submit, busy: _sent || waits, onPressed: busy ? null : _send)
              else
                Column(
                  crossAxisAlignment: .stretch,
                  spacing: 8,
                  children: [
                    for (final (index, choice) in _form.submitChoices.indexed)
                      if (index == 0)
                        MainButton(
                          choice.label,
                          busy: _sent && _pressed == choice,
                          onPressed: busy ? null : () => _send(choice),
                        )
                      else
                        QuietButton(
                          choice.label,
                          busy: _sent && _pressed == choice,
                          onPressed: busy ? null : () => _send(choice),
                        ),
                  ],
                ),
            ],
          ),
        ),
      ),
    );
  }
}

/// A part of a form, under a heading that opens and closes it. One in another
/// has a line above it, and no box of its own.
class const _Section(
  final String title, {
  required final String note,
  required final bool boxed,
  required final bool open,
  required final ValueChanged<bool> onTap,
  required final Widget child,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    final side = boxed ? 16.0 : 0.0;
    final parts = Column(
      crossAxisAlignment: .stretch,
      children: [
        if (!boxed) const Divider(),
        if (title.isNotEmpty)
          Semantics(
            header: true,
            expanded: open,
            child: InkWell(
              onTap: () => onTap(!open),
              child: Container(
                constraints: const BoxConstraints(minHeight: 52),
                padding: .symmetric(horizontal: side, vertical: 8),
                child: Row(
                  spacing: 8,
                  children: [
                    Expanded(child: Text(title, style: TextTheme.of(context).titleMedium)),
                    AnimatedRotation(
                      turns: open ? 0 : -.25,
                      duration: MediaQuery.reduceMotionOf(context)
                          ? .zero
                          : const Duration(milliseconds: 150),
                      child: Icon(
                        LucideIcons.chevronDown,
                        size: 16,
                        color: colors.onSurfaceVariant,
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
        // What was typed stays when it closes.
        Visibility(
          visible: open,
          maintainState: true,
          child: Padding(
            padding: .fromLTRB(side, title.isEmpty ? 16 : 4, side, side),
            child: Column(
              crossAxisAlignment: .stretch,
              spacing: 16,
              children: [if (note.isNotEmpty) Note(note), child],
            ),
          ),
        ),
      ],
    );
    if (!boxed) return parts;
    return Material(
      type: .transparency,
      clipBehavior: .antiAlias,
      shape: RoundedSuperellipseBorder(
        side: BorderSide(color: colors.outlineVariant),
        borderRadius: const .all(.circular(10)),
      ),
      child: parts,
    );
  }
}

/// A screen with [FormField]s to fill in.
mixin FillsIn<T extends StatefulWidget> on State<T> {
  List<Answer> answers = const [];
  List<FormField> _asked = const [];

  /// Sections the user opened or closed, by their name and those around them.
  final _sections = <String, bool>{};
  Map<String, String> problems = const {};

  List<Filled> get filled => [for (final answer in answers) answer.filled];

  /// A field that others depend on changed.
  void refresh(FormField field);

  /// The name of the button that was pressed last, until it is answered.
  String? opening;

  /// A button in the form was pressed.
  void press(FormField field) {}

  /// Something else is filled in now.
  void edited() {}

  /// Finds choices for a field whose integration has them.
  Future<List<Choice>> lookUp(FormField field, String typed) async => const [];

  /// Asks for [fields] from now on. To [keep] is to leave what was filled in
  /// for those that stay. A form that [came] again leaves some of it.
  void ask(List<FormField> fields, {bool keep = false, FormCame came = .opened}) {
    final before = {for (final answer in answers) answer.field.name: answer};
    _asked = fields;
    answers = [
      for (final field in _inputs(fields))
        if (before[field.name] case final answer?
            when keep || came != .opened && _stays(answer, field, came))
          _asAsked(before.remove(field.name)!, field)
        else
          Answer(field),
    ];
    WidgetsBinding.instance.addPostFrameCallback((_) {
      for (final answer in before.values) {
        answer.text.dispose();
      }
    });
  }

  @override
  void dispose() {
    for (final answer in answers) {
      answer.text.dispose();
    }
    super.dispose();
  }

  /// Those that something goes in, also in sections.
  static Iterable<FormField> _inputs(List<FormField> fields) sync* {
    for (final field in fields) {
      switch (field.kind) {
        case FieldKind_Section(:final fields):
          yield* _inputs(fields);
        case FieldKind_Button() || FieldKind_Unknown():
          break;
        default:
          yield field;
      }
    }
  }

  /// Opens the sections that have something wrong in them.
  bool _openTo(Set<String> wrong, List<FormField> fields, [String around = '']) {
    var found = false;
    for (final (index, field) in fields.indexed) {
      if (field.kind case FieldKind_Section(:final fields)) {
        final path = _path(around, field, index);
        if (_openTo(wrong, fields, path)) _sections[path] = found = true;
      } else if (wrong.contains(field.name)) {
        found = true;
      }
    }
    return found;
  }

  /// Whether [answer] stays as [field] takes its place in a form that [came]
  /// again. What the user entered goes over what the integration has when
  /// another form closed. After a change in this one the integration goes
  /// first, as it may have put something else there.
  static bool _stays(Answer answer, FormField field, FormCame came) =>
      answer.isEntered && (came == .returned || Answer(field).isEmpty) && answer.fit(field);

  static String _path(String around, FormField section, int index) =>
      '$around/${section.name.isEmpty ? index : section.name}';

  Answer _asAsked(Answer answer, FormField field) {
    // That it was missing is no longer wrong.
    if (!field.required_ && answer.field.required_) {
      problems = {...problems}..remove(field.name);
    }
    return answer..field = field;
  }

  /// Shows what is wrong, and goes to the first of it.
  void show(List<FormProblem> wrong) {
    setState(() {
      // What is wrong with something that does not show is said for the whole.
      final shown = {for (final answer in answers) answer.field.name};
      problems = {
        for (final problem in wrong) shown.contains(problem.name) ? problem.name : '': problem.text,
      };
      _openTo(problems.keys.toSet(), _asked);
    });
    if (wrong.isEmpty) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      final first = answers.where((answer) => problems.containsKey(answer.field.name));
      // What is wrong with the form as a whole is next to the button.
      if (first.firstOrNull?.key.currentContext case final place? when place.mounted) {
        Scrollable.ensureVisible(place, alignment: .1, duration: const Duration(milliseconds: 200));
      }
    });
  }

  void _changed(Answer answer, VoidCallback change) {
    setState(() {
      change();
      problems = {...problems}..remove(answer.field.name);
    });
    edited();
    if (answer.field.refreshes) refresh(answer.field);
  }

  /// The fields. While [busy] they cannot be changed.
  Widget fields({required bool busy, bool autofocus = false}) => AbsorbPointer(
    absorbing: busy,
    child: _fields(_asked, autofocus: autofocus),
  );

  Widget _section(
    FormField field,
    List<FormField> parts, {
    required String path,
    required bool boxed,
    required bool start,
  }) => _Section(
    field.label,
    note: field.help,
    boxed: boxed,
    open: field.label.isEmpty || (_sections[path] ?? start),
    onTap: (open) => setState(() => _sections[path] = open),
    child: _fields(parts, around: path),
  );

  Widget _fields(List<FormField> fields, {bool autofocus = false, String around = ''}) {
    final answers = Map<FormField, Answer>.identity()
      ..addEntries([for (final answer in this.answers) MapEntry(answer.field, answer)]);
    return Column(
      crossAxisAlignment: .stretch,
      spacing: 16,
      children: [
        for (final (index, field) in fields.indexed)
          switch (field.kind) {
            FieldKind_Section(fields: final parts, open: final start) => _section(
              field,
              parts,
              path: _path(around, field, index),
              boxed: around.isEmpty,
              start: start,
            ),
            FieldKind_Button() => Column(
              crossAxisAlignment: .stretch,
              spacing: 8,
              children: [
                QuietButton(
                  field.label,
                  busy: opening == field.name,
                  onPressed: opening == null ? () => press(field) : null,
                ),
                if (field.help.isNotEmpty) Note(field.help),
              ],
            ),
            FieldKind_Unknown() => Labeled(
              label: field.label,
              note: field.help.isEmpty ? null : field.help,
              child: const Note('Matty can’t show this part of the form.'),
            ),
            _ => KeyedSubtree(
              key: answers[field]!.key,
              child: _field(answers[field]!, autofocus: autofocus && index == 0),
            ),
          },
      ],
    );
  }

  Widget _field(Answer answer, {required bool autofocus}) {
    final field = answer.field;
    final label = field.required_ ? field.label : '${field.label} (optional)';
    final hint = field.hint.isEmpty ? null : field.hint;
    final problem = problems[field.name];
    final note = field.help.isEmpty ? null : field.help;
    return switch (field.kind) {
      FieldKind_Text(:final input, :final long) => LabeledField(
        label: label,
        controller: answer.text,
        hint: hint,
        problem: problem,
        note: note,
        long: long,
        autofocus: autofocus,
        sentences: input == .words,
        hidden: input == .password,
        keyboard: switch (input) {
          .words => long ? .multiline : .text,
          .name => .text,
          .email => .emailAddress,
          .number => const .numberWithOptions(signed: true, decimal: true),
          .password => .visiblePassword,
          .phone => .phone,
          .link => .url,
        },
        action: long ? .newline : .next,
        onChanged: (_) {
          edited();
          if (problem != null) setState(() => problems = {...problems}..remove(field.name));
        },
      ),
      FieldKind_Check() => Column(
        crossAxisAlignment: .stretch,
        spacing: 8,
        children: [
          SwitchRow(
            label,
            about: hint ?? '',
            inForm: true,
            value: answer.checked,
            onChanged: (checked) => _changed(answer, () => answer.checked = checked),
          ),
          if (problem != null) Problem(problem),
          if (note != null) Note(note),
        ],
      ),
      FieldKind_Radio(:final list) => Labeled(
        label: label,
        problem: problem,
        note: note,
        child: Material(
          color: ColorScheme.of(context).surfaceContainer,
          borderRadius: .circular(10),
          clipBehavior: .antiAlias,
          child: Column(
            children: [
              for (final choice in list.listed)
                Semantics(
                  inMutuallyExclusiveGroup: true,
                  child: PickRow(
                    choice.label,
                    height: 44,
                    chosen: answer.chosen.contains(choice),
                    onTap: () => _changed(answer, () => answer.chosen = [choice]),
                  ),
                ),
            ],
          ),
        ),
      ),
      FieldKind_Checks(:final list) => Labeled(
        label: label,
        problem: problem,
        note: note,
        child: Material(
          color: ColorScheme.of(context).surfaceContainer,
          borderRadius: .circular(10),
          clipBehavior: .antiAlias,
          child: Column(
            children: [
              for (final choice in list.listed)
                if (answer.chosen.contains(choice) case final checked)
                  Semantics(
                    checked: checked,
                    child: PickRow(
                      choice.label,
                      height: 44,
                      chosen: false,
                      leading: Icon(
                        checked ? LucideIcons.squareCheck : LucideIcons.square,
                        size: 20,
                        color: checked
                            ? ColorScheme.of(context).primary
                            : ColorScheme.of(context).onSurfaceVariant,
                      ),
                      onTap: () => _changed(
                        answer,
                        () => answer.chosen = [
                          // In the order they are listed.
                          for (final other in list.listed)
                            if (other == choice ? !checked : answer.chosen.contains(other)) other,
                        ],
                      ),
                    ),
                  ),
            ],
          ),
        ),
      ),
      FieldKind_Matrix(:final rows, :final columns, :final many) => Labeled(
        label: label,
        problem: problem,
        note: note,
        child: Column(
          spacing: 8,
          children: [
            for (final (index, row) in rows.indexed)
              Row(
                spacing: 12,
                children: [
                  Expanded(
                    child: ExcludeSemantics(
                      child: Text(row.label, style: TextTheme.of(context).bodyLarge),
                    ),
                  ),
                  Expanded(
                    child: Semantics(
                      container: true,
                      label: row.label,
                      child: ChoiceBox(
                        _checked(answer, index, columns).map((choice) => choice.label).join(', '),
                        hint: 'None',
                        icon: LucideIcons.chevronDown,
                        onTap: () async {
                          FocusManager.instance.primaryFocus?.unfocus();
                          final chosen = await choose(
                            context,
                            title: row.label,
                            list: ChoiceList(source: .listed, listed: columns, start: const []),
                            chosen: _checked(answer, index, columns),
                            many: many,
                            none: true,
                          );
                          if (chosen == null || !mounted) return;
                          _changed(
                            answer,
                            () =>
                                answer.rows = [...answer.rows]
                                  ..[index] = [for (final choice in chosen) choice.value],
                          );
                        },
                      ),
                    ),
                  ),
                ],
              ),
          ],
        ),
      ),
      // `_fields` shows these.
      FieldKind_Section() || FieldKind_Button() || FieldKind_Unknown() => const SizedBox.shrink(),
      FieldKind_Menu(:final list, :final many) => Labeled(
        label: label,
        problem: problem,
        note: note,
        child: ChoiceBox(
          answer.chosen.map((choice) => choice.label).join(', '),
          hint: hint ?? 'Choose',
          icon: LucideIcons.chevronDown,
          onTap: () async {
            FocusManager.instance.primaryFocus?.unfocus();
            final chosen = await choose(
              context,
              title: field.label,
              list: list,
              chosen: answer.chosen,
              many: many,
              none: !field.required_,
              lookUp: list.source == .integration ? (typed) => lookUp(field, typed) : null,
            );
            if (chosen == null || !mounted) return;
            _changed(answer, () => answer.chosen = chosen);
          },
        ),
      ),
      FieldKind_Day(:final withTime, :final first, :final last, :final step, :final zone) =>
        Labeled(
          label: label,
          problem: problem,
          note: note,
          child: ChoiceBox(
            switch (answer.at) {
              final at? => _written(at, withTime: withTime),
              null => '',
            },
            hint: hint ?? (withTime ? 'Choose a day and a time' : 'Choose a day'),
            icon: LucideIcons.calendar,
            onClear: field.required_ ? null : () => _changed(answer, () => answer.at = null),
            onTap: () async {
              FocusManager.instance.primaryFocus?.unfocus();
              final at = await _pickMoment(
                title: field.label,
                withTime: withTime,
                start: answer.at,
                first: _moment(first, withTime: false, zone: zone),
                last: _moment(last, withTime: false, zone: zone),
                step: step,
                zone: zone,
              );
              if (at == null || !mounted) return;
              _changed(answer, () => answer.at = at);
            },
          ),
        ),
    };
  }

  /// What is chosen in a row, in the order of the choices.
  static List<Choice> _checked(Answer answer, int row, List<Choice> columns) => [
    for (final column in columns)
      if (answer.rows[row].contains(column.value)) column,
  ];

  String _written(DateTime at, {required bool withTime}) {
    final words = MaterialLocalizations.of(context);
    final day = '${words.formatMediumDate(at)}, ${at.year}';
    if (!withTime) return day;
    final time = words.formatTimeOfDay(
      .fromDateTime(at),
      alwaysUse24HourFormat: MediaQuery.alwaysUse24HourFormatOf(context),
    );
    return '$day at $time';
  }

  Future<DateTime?> _pickMoment({
    required String title,
    required bool withTime,
    required DateTime? start,
    required DateTime? first,
    required DateTime? last,
    required int step,
    required String zone,
  }) async {
    final now = _clock(DateTime.now().millisecondsSinceEpoch, zone);
    // The last day counts until its end. One before the first is no limit.
    final end = last == null || first != null && last.isBefore(first)
        ? null
        : DateTime.utc(last.year, last.month, last.day, 23, 59);
    var at = start ?? DateTime.utc(now.year, now.month, now.day, withTime ? 9 : 0);
    if (first != null && at.isBefore(first)) at = first;
    if (end != null && at.isAfter(end)) at = end;
    if (withTime) at = _onStep(at, step);
    final picked = await pickDate(
      context,
      title: title,
      withTime: withTime,
      start: _here(at),
      first: first == null ? null : _here(first),
      last: end == null ? null : _here(end),
      // The wheel turns by a part of an hour.
      step: step.gcd(60),
    );
    return picked == null ? null : _onStep(picked, withTime ? step : 1);
  }
}
