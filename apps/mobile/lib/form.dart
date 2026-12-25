import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

/// A labeled box to type in, with what is wrong below it.
class const LabeledField({
  super.key,
  required final String label,
  required final TextEditingController controller,
  final String? hint,
  final String? problem,

  /// Something to know about it, below the box.
  final String? note,

  /// It can be read but not changed.
  final bool locked = false,
  final TextInputType? keyboard,
  final TextInputAction? action,
  final List<String>? autofill,
  final int? digits,
  final bool hidden = false,
  final bool autofocus = false,

  /// Names and titles, where each word starts with a capital.
  final bool words = false,

  /// Something said in sentences.
  final bool sentences = false,

  /// More than one line can be written.
  final bool long = false,
  final Widget? end,
  final VoidCallback? onSubmitted,
  final ValueChanged<String>? onChanged,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: .stretch,
    spacing: 6,
    children: [
      ExcludeSemantics(child: Text(label, style: TextTheme.of(context).labelLarge)),
      Semantics(
        container: true,
        label: label,
        child: TextField(
          controller: controller,
          readOnly: locked,
          enableInteractiveSelection: !locked,
          style: locked
              ? TextTheme.of(context).bodyLarge!
                    .copyWith(color: ColorScheme.of(context).onSurfaceVariant)
              : null,
          autofocus: autofocus,
          obscureText: hidden,
          minLines: 1,
          maxLines: long ? 6 : 1,
          autocorrect: false,
          textCapitalization: words ? .words : (sentences ? .sentences : .none),
          enableSuggestions: false,
          keyboardType: keyboard,
          textInputAction: action,
          autofillHints: autofill,
          inputFormatters: [
            if (digits case final digits?) ...[
              FilteringTextInputFormatter.digitsOnly,
              LengthLimitingTextInputFormatter(digits),
            ],
          ],
          onChanged: onChanged,
          onSubmitted: (_) => onSubmitted?.call(),
          decoration: InputDecoration(
            hintText: hint,
            suffixIcon: end,
            suffixIconConstraints: const BoxConstraints(),
            contentPadding: const .symmetric(horizontal: 12, vertical: 11),
            border: const OutlineInputBorder(borderRadius: .all(.circular(10)), borderSide: .none),
          ),
        ),
      ),
      if (problem case final problem?) Problem(problem),
      if (note case final note?) Note(note),
    ],
  );
}

/// Something to know, in quiet text.
class const Note(final String text, {super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Text(
    text,
    style: TextTheme.of(context).bodySmall!
        .copyWith(color: ColorScheme.of(context).onSurfaceVariant),
  );
}

/// What is wrong, in red.
class const Problem(final String message, {super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Semantics(
    container: true,
    liveRegion: true,
    child: Text(
      message,
      style: TextTheme.of(context).bodySmall!.copyWith(color: ColorScheme.of(context).error),
    ),
  );
}

/// The screen's one filled button, which shows that it is working.
class const MainButton(
  final String label, {
  super.key,
  required final bool busy,
  required final VoidCallback onPressed,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => FilledButton(
    onPressed: busy ? null : onPressed,
    child: busy
        ? SizedBox.square(
            dimension: 20,
            child: CircularProgressIndicator.adaptive(semanticsLabel: label),
          )
        : Text(label),
  );
}
