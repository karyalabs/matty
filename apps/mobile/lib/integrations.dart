import 'dart:async';

import 'package:cupertino_ui/cupertino_ui.dart' show CupertinoDatePicker, CupertinoDatePickerMode;
import 'package:flutter/foundation.dart' show listEquals;
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart' hide Form, FormField;

import 'core.dart';
import 'form.dart';
import 'message.dart';
import 'parts.dart';
import 'src/rust/api/integrations.dart';

/// The buttons and menus at the end of an integration's card.
class const CardActions(final List<CardAction> actions, {super.key, required final String postId})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final core = Core.of(context);
    return Padding(
      padding: const .only(top: 4),
      child: Wrap(
        spacing: 8,
        runSpacing: 8,
        children: [
          for (final action in actions)
            if (action.menu case final menu?)
              _CardMenu(
                action,
                menu,
                key: ValueKey(action.id),
                postId: postId,
                busy: core.acting.contains((postId, action.id)),
              )
            else
              _CardButton(
                action,
                key: ValueKey(action.id),
                busy: core.acting.contains((postId, action.id)),
                onPressed: () => core.runAction(postId, action.id),
              ),
        ],
      ),
    );
  }
}

class const _CardButton(
  final CardAction action, {
  super.key,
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
    final edge = switch (action.look) {
      ActionLook_Good() => const Color(0xff2e9e5b),
      ActionLook_Warning() => const Color(0xffd08700),
      ActionLook_Color(:final rgb) => Color(0xff000000 | rgb),
      _ => colors.outlineVariant,
    };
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
          dimension: 18,
          child: CircularProgressIndicator.adaptive(semanticsLabel: 'Sending'),
        ),
    ],
  );
}

class const _CardMenu(
  final CardAction action,
  final ChoiceList menu, {
  super.key,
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
      core.runAction(postId, action.id, picked.first.value);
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
              const Icon(LucideIcons.chevronDown, size: 18),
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
    return Scaffold(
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
                padding: .only(bottom: MediaQuery.paddingOf(context).bottom),
                itemCount: choices.length,
                itemBuilder: (context, index) {
                  final choice = choices[index];
                  final chosen = _chosen.contains(choice);
                  return ListTile(
                    minTileHeight: 52,
                    selected: chosen,
                    title: Text(choice.label, style: TextTheme.of(context).bodyLarge),
                    trailing: chosen ? const Icon(LucideIcons.check, size: 20) : null,
                    onTap: () => _pick(choice),
                  );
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
class _Answer(final FormField field) {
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
    FieldKind_Radio(:final list) || FieldKind_Menu(:final list) => startOf(list),
    _ => const [],
  };
  late DateTime? at = switch (field.kind) {
    FieldKind_Day(:final start, :final withTime) => _moment(start, withTime: withTime),
    _ => null,
  };

  Filled get filled => Filled(
    name: field.name,
    value: switch (field.kind) {
      FieldKind_Text() => .text(text: text.text),
      FieldKind_Check() => .check(checked: checked),
      FieldKind_Radio() || FieldKind_Menu() => .chosen(choices: chosen),
      FieldKind_Day(withTime: true) => .time(at: at?.millisecondsSinceEpoch),
      FieldKind_Day() => .day(
        day: switch (at) {
          final at? => Day(year: at.year, month: at.month, day: at.day),
          null => null,
        },
      ),
    },
  );
}

/// The moment an integration means. A day without a time is at nine.
DateTime? _moment(String text, {required bool withTime}) {
  if (text.isEmpty) return null;
  if (withTime) {
    if (momentFrom(text: text) case final at?) return .fromMillisecondsSinceEpoch(at);
  }
  final now = DateTime.now();
  final day = dayFrom(
    text: text,
    today: Day(year: now.year, month: now.month, day: now.day),
  );
  return day == null ? null : DateTime(day.year, day.month, day.day, withTime ? 9 : 0);
}

class _FormScreenState extends State<FormScreen> {
  late final _core = Core.read(context);
  final _scroll = ScrollController();
  late Form _form = widget.form;
  late List<_Answer> _answers = _form.fields.map(_Answer.new).toList();
  Map<String, String> _problems = const {};

  /// It was sent, or a field changed what it asks. The integration has not
  /// answered yet.
  bool _sent = false;
  bool _changing = false;
  late final StreamSubscription<List<FormProblem>> _refused;

  @override
  void initState() {
    super.initState();
    _core.addListener(_follow);
    _refused = _core.formProblems.stream.listen((problems) {
      setState(() => _sent = _changing = false);
      _show(problems);
    });
  }

  @override
  void dispose() {
    _core.removeListener(_follow);
    _refused.cancel();
    _scroll.dispose();
    for (final answer in _answers) {
      answer.text.dispose();
    }
    super.dispose();
  }

  /// Shows the next step, or closes when there is none.
  void _follow() {
    final form = _core.form;
    if (form == null) {
      final route = ModalRoute.of(context);
      if (route == null || !route.isActive) return;
      Navigator.of(context)
        ..popUntil((other) => other == route)
        ..pop();
      return;
    }
    if (form.number == _form.number) return;
    final before = _answers;
    // A step that follows starts at its top. One that only changed stays.
    if (!_changing && _scroll.hasClients) _scroll.jumpTo(0);
    setState(() {
      _form = form;
      _answers = form.fields.map(_Answer.new).toList();
      _problems = const {};
      _sent = _changing = false;
    });
    WidgetsBinding.instance.addPostFrameCallback((_) {
      for (final answer in before) {
        answer.text.dispose();
      }
    });
  }

  List<Filled> get _filled => [for (final answer in _answers) answer.filled];

  void _show(List<FormProblem> problems) {
    setState(() => _problems = {for (final problem in problems) problem.name: problem.text});
    if (problems.isEmpty) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      final first = _answers.where((answer) => _problems.containsKey(answer.field.name));
      // What is wrong with the form as a whole is next to the button.
      if (first.firstOrNull?.key.currentContext case final place? when place.mounted) {
        Scrollable.ensureVisible(place, alignment: .1, duration: const Duration(milliseconds: 200));
      }
    });
  }

  void _send() {
    FocusScope.of(context).unfocus();
    final problems = sendForm(number: _form.number, filled: _filled);
    _show(problems);
    if (problems.isEmpty) setState(() => _sent = true);
  }

  void _changed(_Answer answer, VoidCallback change) {
    setState(() {
      change();
      _problems = {..._problems}..remove(answer.field.name);
    });
    if (!answer.field.refreshes) return;
    final waits = formChanged(number: _form.number, name: answer.field.name, filled: _filled);
    if (waits) setState(() => _changing = true);
  }

  @override
  Widget build(BuildContext context) {
    final busy = _sent || _changing;
    return PopScope(
      onPopInvokedWithResult: (popped, _) {
        if (popped) _core.closeForm(_form.number);
      },
      child: Scaffold(
        appBar: AppBar(titleSpacing: 0, title: Text(_form.title), bottom: const BarLine()),
        body: SingleChildScrollView(
          controller: _scroll,
          keyboardDismissBehavior: .onDrag,
          padding: .fromLTRB(16, 16, 16, 16 + MediaQuery.paddingOf(context).bottom),
          child: Column(
            crossAxisAlignment: .stretch,
            spacing: 20,
            children: [
              if (_form.introduction.isNotEmpty) Blocks(_form.introduction),
              AbsorbPointer(
                absorbing: busy,
                child: Column(
                  crossAxisAlignment: .stretch,
                  spacing: 20,
                  children: [
                    for (final answer in _answers)
                      KeyedSubtree(key: answer.key, child: _field(answer)),
                  ],
                ),
              ),
              if (_problems[''] case final problem?) Problem(problem),
              MainButton(_form.submit, busy: busy, onPressed: _send),
            ],
          ),
        ),
      ),
    );
  }

  Widget _field(_Answer answer) {
    final field = answer.field;
    final label = field.required_ ? field.label : '${field.label} (optional)';
    final hint = field.hint.isEmpty ? null : field.hint;
    final problem = _problems[field.name];
    final note = field.help.isEmpty ? null : field.help;
    return switch (field.kind) {
      FieldKind_Text(:final input, :final long) => LabeledField(
        label: label,
        controller: answer.text,
        hint: hint,
        problem: problem,
        note: note,
        long: long,
        sentences: input == .words,
        hidden: input == .password,
        keyboard: switch (input) {
          .words => long ? .multiline : .text,
          .email => .emailAddress,
          .number => const .numberWithOptions(signed: true, decimal: true),
          .password => .visiblePassword,
          .phone => .phone,
          .link => .url,
        },
        action: long ? .newline : .next,
        onChanged: problem == null
            ? null
            : (_) => setState(() => _problems = {..._problems}..remove(field.name)),
      ),
      FieldKind_Check() => Column(
        crossAxisAlignment: .stretch,
        spacing: 6,
        children: [
          SwitchListTile.adaptive(
            contentPadding: .zero,
            value: answer.checked,
            onChanged: (checked) => _changed(answer, () => answer.checked = checked),
            title: Text(label),
            subtitle: hint == null ? null : Text(hint),
          ),
          if (problem != null) Problem(problem),
          if (note != null) Note(note),
        ],
      ),
      FieldKind_Radio(:final list) => _Labeled(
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
                  child: ListTile(
                    minTileHeight: 44,
                    selected: answer.chosen.contains(choice),
                    title: Text(choice.label, style: TextTheme.of(context).bodyLarge),
                    trailing: answer.chosen.contains(choice)
                        ? const Icon(LucideIcons.check, size: 20)
                        : null,
                    onTap: () => _changed(answer, () => answer.chosen = [choice]),
                  ),
                ),
            ],
          ),
        ),
      ),
      FieldKind_Menu(:final list, :final many) => _Labeled(
        label: label,
        problem: problem,
        note: note,
        child: _Box(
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
              lookUp: list.source == .integration
                  ? (typed) => _core.lookUp(_form.number, field.name, typed, _filled)
                  : null,
            );
            if (chosen == null || !mounted) return;
            _changed(answer, () => answer.chosen = chosen);
          },
        ),
      ),
      FieldKind_Day(:final withTime, :final first, :final last) => _Labeled(
        label: label,
        problem: problem,
        note: note,
        child: _Box(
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
              first: _moment(first, withTime: false),
              last: _moment(last, withTime: false),
            );
            if (at == null || !mounted) return;
            _changed(answer, () => answer.at = at);
          },
        ),
      ),
    };
  }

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
  }) {
    final today = DateUtils.dateOnly(DateTime.now());
    // The last day counts until its end.
    final end = last == null ? null : DateTime(last.year, last.month, last.day, 23, 59);
    var at = start ?? (withTime ? today.add(const Duration(hours: 9)) : today);
    if (first != null && at.isBefore(first)) at = first;
    if (end != null && at.isAfter(end)) at = end;
    return showModalBottomSheet<DateTime>(
      context: context,
      isScrollControlled: true,
      useSafeArea: true,
      sheetAnimationStyle: MediaQuery.reduceMotionOf(context) ? .noAnimation : null,
      builder: (context) => PickerSheet(
        title: title,
        picker: CupertinoDatePicker(
          mode: withTime ? CupertinoDatePickerMode.dateAndTime : CupertinoDatePickerMode.date,
          initialDateTime: at,
          minimumDate: first,
          maximumDate: end,
          use24hFormat: MediaQuery.alwaysUse24HourFormatOf(context),
          onDateTimeChanged: (value) => at = value,
        ),
        onDone: () => Navigator.pop(context, at),
      ),
    );
  }
}

/// Something other than a box to type in, with its label above and what is
/// wrong below.
class const _Labeled({
  required final String label,
  required final String? problem,
  required final String? note,
  required final Widget child,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Semantics(
    container: true,
    explicitChildNodes: true,
    label: label,
    child: Column(
      crossAxisAlignment: .stretch,
      spacing: 6,
      children: [
        ExcludeSemantics(child: Text(label, style: TextTheme.of(context).labelLarge)),
        child,
        if (problem case final problem?) Problem(problem),
        if (note case final note?) Note(note),
      ],
    ),
  );
}

/// Looks like a box to type in. A tap opens what to choose from.
class const _Box(
  final String value, {
  required final String hint,
  required final IconData icon,
  required final VoidCallback onTap,
  final VoidCallback? onClear,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    return Material(
      color: colors.surfaceContainer,
      borderRadius: .circular(10),
      clipBehavior: .antiAlias,
      child: Row(
        children: [
          Expanded(
            child: Semantics(
              button: true,
              child: InkWell(
                onTap: onTap,
                child: Container(
                  constraints: const BoxConstraints(minHeight: 44),
                  // As far in as what is typed in a box.
                  padding: const .symmetric(horizontal: 16, vertical: 11),
                  alignment: .centerLeft,
                  child: Text(
                    value.isEmpty ? hint : value,
                    style: TextTheme.of(context).bodyLarge!
                        .copyWith(color: value.isEmpty ? colors.onSurfaceVariant : null),
                  ),
                ),
              ),
            ),
          ),
          if (value.isNotEmpty && onClear != null)
            IconButton(
              tooltip: 'Clear',
              onPressed: onClear,
              icon: Icon(LucideIcons.x, size: 18, color: colors.onSurfaceVariant),
            )
          else
            Padding(
              padding: const .only(right: 13),
              child: Icon(icon, size: 18, color: colors.onSurfaceVariant),
            ),
        ],
      ),
    );
  }
}
