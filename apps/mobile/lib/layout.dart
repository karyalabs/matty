// What an integration lays a message out in, below its text.

import 'dart:math' show max, min;

import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'core.dart';
import 'files.dart';
import 'integrations.dart';
import 'links.dart';
import 'message.dart' show Blocks;
import 'src/rust/api/integrations.dart'
    show ActionLook, ActionLook_Color, ActionLook_Main, ActionLook_Plain;
import 'src/rust/api/layout.dart';

/// The parts of the message [postId]. The ones that open and close, or show
/// more, are kept by [at], which is where these parts are in it.
class const Parts(
  final List<Part> parts, {
  super.key,
  required final String postId,
  final String at = '',
  final int gap = 0,
  final bool across = false,

  /// They take the width they need, and not all there is.
  final bool snug = false,
}) extends StatelessWidget {
  bool get _snug => snug || across;

  @override
  Widget build(BuildContext context) {
    final children = [
      for (final (index, part) in parts.indexed) _part(context, part, '$at/$index'),
    ];
    return across
        ? Wrap(
            spacing: gap.toDouble(),
            runSpacing: gap.toDouble(),
            crossAxisAlignment: .center,
            children: children,
          )
        : Column(crossAxisAlignment: .start, spacing: gap.toDouble(), children: children);
  }

  Widget _part(BuildContext context, Part part, String at) {
    final colors = ColorScheme.of(context);
    final text = TextTheme.of(context);
    return switch (part) {
      Part_Text(:final blocks, :final quiet, :final small) => DefaultTextStyle.merge(
        style: (small ? text.bodySmall : text.bodyLarge)!.copyWith(
          color: quiet ? colors.onSurfaceVariant : null,
        ),
        child: Blocks(blocks),
      ),
      Part_Facts(:final facts) => _Facts(facts),
      Part_Picture(:final image?, :final width, :final height, :final person, :final side) =>
        _inRow(
          side,
          AttachedImage(
            image,
            most: Size(width.toDouble(), height.toDouble()),
            round: person,
            onTap: () => openImages(context, [image]),
          ),
        ),
      Part_Picture(:final about, :final side) =>
        about.isEmpty
            ? const SizedBox.shrink()
            : _inRow(
                side,
                Text(about, style: text.bodySmall!.copyWith(color: colors.onSurfaceVariant)),
              ),
      Part_Line() => across ? const SizedBox.shrink() : const Divider(height: 16),
      Part_Action(:final action) => ActionControl(action, postId: postId),
      final Part_Group group => _group(context, group, at),
      Part_Fold(:final heading, :final parts, :final closed) => _Fold(
        heading: Parts(heading, postId: postId, at: '$at/heading', snug: true),
        id: '$postId$at',
        closed: closed,
        child: Parts(parts, postId: postId, at: at),
      ),
      Part_Columns(:final columns, :final gap) => _columns(columns, gap, at),
    };
  }

  Widget _inRow(Side side, Widget child) => _snug
      ? child
      : Align(
          alignment: switch (side) {
            .start => .centerStart,
            .center => .center,
            .end => .centerEnd,
          },
          heightFactor: 1,
          child: child,
        );

  Widget _group(BuildContext context, Part_Group group, String at) {
    final colors = ColorScheme.of(context);
    Widget child = Parts(
      group.parts,
      postId: postId,
      at: at,
      gap: group.gap,
      across: group.across,
      snug: _snug,
    );
    if (group.most case final most?) child = _Shortened(child, most: most, id: '$postId$at');
    if (group.accent case final accent?) {
      child = DecoratedBox(
        decoration: BoxDecoration(
          border: BorderDirectional(start: BorderSide(color: _color(accent, colors), width: 3)),
        ),
        child: Padding(padding: const .directional(start: 12), child: child),
      );
    }
    if (!group.border && !group.gray) return child;
    return Container(
      width: _snug ? null : .infinity,
      padding: const .all(12),
      decoration: ShapeDecoration(
        color: group.gray ? colors.surfaceContainer : null,
        shape: RoundedSuperellipseBorder(
          borderRadius: const .all(.circular(10)),
          side: group.border ? BorderSide(color: colors.outlineVariant) : .none,
        ),
      ),
      child: child,
    );
  }

  Widget _columns(List<PartColumn> columns, int gap, String at) => LayoutBuilder(
    builder: (context, box) {
      final children = [
        for (final (index, column) in columns.indexed)
          Parts(
            column.parts,
            postId: postId,
            at: '$at/$index',
            gap: column.gap,
            snug: !column.wide,
          ),
      ];
      // Narrower than that hardly a word fits next to another.
      final least = MediaQuery.textScalerOf(context).scale(96);
      if (box.maxWidth < (least + gap) * columns.length - gap) {
        return Column(crossAxisAlignment: .start, spacing: gap.toDouble(), children: children);
      }
      final wide = columns.where((column) => column.wide).length;
      final room = box.maxWidth - gap * (columns.length - 1) - least * wide;
      final most = BoxConstraints(maxWidth: room / max(1, columns.length - wide));
      return Row(
        spacing: gap.toDouble(),
        children: [
          for (final (index, child) in children.indexed)
            columns[index].wide
                ? Expanded(child: child)
                : ConstrainedBox(constraints: most, child: child),
        ],
      );
    },
  );
}

/// The color an integration asks for by name, or its own.
Color _color(ActionLook look, ColorScheme colors) => switch (look) {
  ActionLook_Plain() => colors.outlineVariant,
  ActionLook_Main() => colors.primary,
  ActionLook_Color(:final rgb) => Color(0xff000000 | rgb),
  _ => edgeOf(look, colors),
};

/// [color] for words: nearer to that of other text until it can be read.
Color _ink(Color color, ColorScheme colors) {
  final behind = colors.surfaceContainer.computeLuminance();
  for (var mix = 0.0; mix < 1; mix += 0.1) {
    final ink = Color.lerp(color, colors.onSurface, mix)!;
    final light = ink.computeLuminance();
    if ((max(light, behind) + 0.05) / (min(light, behind) + 0.05) >= 4.5) return ink;
  }
  return colors.onSurface;
}

class const _Facts(final List<PartFact> facts) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    // In large text half of the width cuts words in two.
    final halves = MediaQuery.textScalerOf(context).scale(16) < 24;
    final rows = <Widget>[];
    for (var index = 0; index < facts.length; index++) {
      final fact = facts[index];
      final next = facts.elementAtOrNull(index + 1);
      if (halves && fact.short && next != null && next.short) {
        index++;
        rows.add(
          Row(
            crossAxisAlignment: .start,
            spacing: 12,
            children: [
              Expanded(child: _Fact(fact)),
              Expanded(child: _Fact(next)),
            ],
          ),
        );
      } else {
        rows.add(_Fact(fact));
      }
    }
    return Column(crossAxisAlignment: .start, spacing: 8, children: rows);
  }
}

class const _Fact(final PartFact fact) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    final text = TextTheme.of(context);
    final value = DefaultTextStyle.merge(
      style: text.bodyLarge!.copyWith(
        color: switch ((fact.url, fact.look)) {
          (_?, _) => colors.primary,
          (_, ActionLook_Plain()) => null,
          (_, final look) => _ink(_color(look, colors), colors),
        },
      ),
      child: Blocks(fact.value),
    );
    return Column(
      crossAxisAlignment: .start,
      children: [
        if (fact.label.isNotEmpty) Text(fact.label, style: text.labelLarge),
        if (fact.url case final url?)
          Semantics(
            container: true,
            link: true,
            child: InkWell(onTap: () => followLink(context, url, disguise: null), child: value),
          )
        else
          value,
      ],
    );
  }
}

/// Parts under a heading that opens and closes them.
class const _Fold({
  required final Widget heading,
  required final Widget child,
  required final String id,
  required final bool closed,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    final open = Core.watch(context, #folds, (core) => core.folds[id]) ?? !closed;
    return DecoratedBox(
      decoration: ShapeDecoration(
        shape: RoundedSuperellipseBorder(
          borderRadius: const .all(.circular(10)),
          side: BorderSide(color: colors.outlineVariant),
        ),
      ),
      child: Column(
        crossAxisAlignment: .stretch,
        children: [
          Semantics(
            expanded: open,
            child: InkWell(
              onTap: () => Core.read(context).fold(id, open: !open),
              customBorder: const RoundedSuperellipseBorder(borderRadius: .all(.circular(10))),
              child: Container(
                constraints: const BoxConstraints(minHeight: 44),
                padding: const .symmetric(horizontal: 12, vertical: 8),
                child: Row(
                  spacing: 8,
                  children: [
                    Expanded(child: heading),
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
          if (open) Padding(padding: const .fromLTRB(12, 0, 12, 12), child: child),
        ],
      ),
    );
  }
}

/// Shows no more than [most] of [child] until the user asks.
class const _Shortened(final Widget child, {required final int most, required final String id})
    extends StatefulWidget {
  @override
  State<_Shortened> createState() => _ShortenedState();
}

class _ShortenedState extends State<_Shortened> {
  bool _more = false;

  @override
  Widget build(BuildContext context) {
    if (Core.watch(context, #folds, (core) => core.folds[widget.id]) ?? false) {
      return widget.child;
    }
    Widget child = SingleChildScrollView(
      physics: const NeverScrollableScrollPhysics(),
      child: widget.child,
    );
    if (_more) {
      child = ShaderMask(
        blendMode: .dstIn,
        shaderCallback: (box) => LinearGradient(
          begin: .topCenter,
          end: .bottomCenter,
          // Gone where the button is.
          stops: [1 - 76 / widget.most, 1 - 40 / widget.most],
          colors: const [Colors.black, Colors.transparent],
        ).createShader(box),
        child: child,
      );
    }
    return ConstrainedBox(
      constraints: BoxConstraints(maxHeight: widget.most.toDouble()),
      child: Stack(
        children: [
          NotificationListener<ScrollMetricsNotification>(
            onNotification: (scroll) {
              final more = scroll.metrics.maxScrollExtent > 0;
              if (more != _more) setState(() => _more = more);
              return true;
            },
            child: child,
          ),
          // Over it, so that nothing moves when it comes.
          if (_more)
            PositionedDirectional(
              start: 0,
              bottom: 0,
              child: TextButton(
                onPressed: () => Core.read(context).fold(widget.id, open: true),
                style: TextButton.styleFrom(padding: .zero),
                child: const Text('Show more'),
              ),
            ),
        ],
      ),
    );
  }
}
