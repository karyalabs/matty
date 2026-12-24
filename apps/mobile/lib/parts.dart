import 'package:material_ui/material_ui.dart';

import 'core.dart';

/// Someone's picture, or their initials until it arrives.
class const Avatar({
  super.key,
  required final String userId,
  required final String name,
  final double size = 36,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    final picture = Core.of(context).avatars[userId];
    return ExcludeSemantics(
      child: ClipOval(
        child: SizedBox.square(
          dimension: size,
          child: picture != null
              ? Image.memory(picture, fit: .cover, gaplessPlayback: true)
              : ColoredBox(
                  color: colors.surfaceContainer,
                  child: Center(
                    child: Text(
                      initials(name),
                      textScaler: .noScaling,
                      style: TextStyle(
                        fontSize: size * .36,
                        fontWeight: .w600,
                        color: colors.onSurfaceVariant,
                      ),
                    ),
                  ),
                ),
        ),
      ),
    );
  }
}

/// LL for Lumen Labs.
String initials(String name) =>
    name.split(' ').where((word) => word.isNotEmpty).take(2).map((w) => w.characters.first).join();

/// How many messages mention the user.
class const MentionBadge(final int count, {super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Badge.count(
    count: count,
    largeSize: 20,
    padding: const .symmetric(horizontal: 6),
    textStyle: const TextStyle(fontSize: 13, fontWeight: .w600),
  );
}

/// A word between two lines, such as the day above its first message.
class const LabeledLine(final String label, {super.key, final Color? color})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final line = Expanded(child: Divider(color: color));
    return Semantics(
      container: true,
      header: true,
      child: Padding(
        padding: const .fromLTRB(16, 12, 16, 2),
        child: Row(
          spacing: 12,
          children: [
            line,
            ConstrainedBox(
              constraints: BoxConstraints(maxWidth: MediaQuery.widthOf(context) - 120),
              child: Text(
                label,
                textAlign: .center,
                style: TextTheme.of(context).bodySmall!.copyWith(
                  fontWeight: .w600,
                  color: color ?? ColorScheme.of(context).onSurfaceVariant,
                ),
              ),
            ),
            line,
          ],
        ),
      ),
    );
  }
}

/// What an empty screen says.
class const EmptyNote(final String text, {super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Padding(
    padding: const .all(32),
    child: Text(
      text,
      textAlign: .center,
      style: TextTheme.of(context).bodyMedium!
          .copyWith(color: ColorScheme.of(context).onSurfaceVariant),
    ),
  );
}
