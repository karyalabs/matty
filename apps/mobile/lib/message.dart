import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';
import 'package:url_launcher/url_launcher.dart';

import 'core.dart';
import 'dates.dart';
import 'parts.dart';
import 'src/rust/api/actions.dart' as rust;
import 'src/rust/api/rows.dart';

/// One message. Holding it opens its menu.
class const Message(
  final PostRow post, {
  super.key,
  required final bool showsAuthor,

  /// Null inside a thread, where there is nothing further to open.
  required final VoidCallback? onOpenThread,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    final text = TextTheme.of(context);
    final quiet = text.bodySmall!.copyWith(color: colors.onSurfaceVariant);
    return InkWell(
      onLongPress: () {
        HapticFeedback.mediumImpact();
        showMessageMenu(context, post, onOpenThread: onOpenThread);
      },
      child: Opacity(
        opacity: post.sending ? .5 : 1,
        child: Padding(
          padding: .fromLTRB(16, showsAuthor ? 8 : 2, 16, 2),
          child: Row(
            crossAxisAlignment: .start,
            spacing: 10,
            children: [
              if (showsAuthor)
                Avatar(userId: post.userId, name: post.author)
              else
                const SizedBox(width: 36),
              Expanded(
                child: Column(
                  crossAxisAlignment: .start,
                  children: [
                    if (showsAuthor)
                      Row(
                        crossAxisAlignment: .baseline,
                        textBaseline: .alphabetic,
                        spacing: 8,
                        children: [
                          Flexible(
                            child: Text(
                              post.author,
                              overflow: .ellipsis,
                              style: text.bodyLarge!.copyWith(fontWeight: .w600),
                            ),
                          ),
                          Text(Moment(post.createdAt).time(context), style: quiet),
                          if (post.saved)
                            Icon(
                              Icons.bookmark,
                              size: 14,
                              color: colors.primary,
                              semanticLabel: 'Saved',
                            ),
                        ],
                      ),
                    DefaultTextStyle.merge(
                      style: text.bodyLarge!.copyWith(
                        color: post.system ? colors.onSurfaceVariant : null,
                      ),
                      child: Blocks(post.blocks),
                    ),
                    if (post.edited) Text('Edited', style: quiet),
                    for (final image in post.images) AttachedImage(image),
                    if (post.hasMore)
                      Text('Has an attachment that Matty can’t show here yet', style: quiet),
                    if (post.reactions.isNotEmpty)
                      Wrap(
                        spacing: 6,
                        children: [
                          for (final chip in post.reactions) Reaction(chip, postId: post.id),
                        ],
                      ),
                    if (onOpenThread != null && post.replies > 0)
                      Semantics(
                        container: true,
                        button: true,
                        child: InkWell(
                          onTap: onOpenThread,
                          child: Container(
                            constraints: const BoxConstraints(minHeight: 40),
                            alignment: .centerLeft,
                            child: Text.rich(
                              TextSpan(
                                text: post.replies == 1 ? '1 reply' : '${post.replies} replies',
                                style: text.labelLarge!.copyWith(color: colors.primary),
                                children: [
                                  if (post.lastReplyAt > 0)
                                    TextSpan(
                                      text:
                                          '  Last reply ${Moment(post.lastReplyAt).short(context)}',
                                      style: quiet,
                                    ),
                                ],
                              ),
                            ),
                          ),
                        ),
                      ),
                  ],
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

/// An emoji under a message. A tap adds the user's own, or takes it back.
class const Reaction(final ReactionChip chip, {super.key, required final String postId})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    final picture = chip.custom ? Core.of(context).customEmoji[chip.name] : null;
    return Semantics(
      container: true,
      button: true,
      selected: chip.mine,
      label: '${chip.name.replaceAll('_', ' ')}, ${chip.count}',
      excludeSemantics: true,
      child: InkWell(
        onTap: () {
          HapticFeedback.selectionClick();
          rust.toggleReaction(postId: postId, name: chip.name);
        },
        child: Padding(
          padding: const .symmetric(vertical: 5),
          child: Container(
            padding: const .symmetric(horizontal: 10, vertical: 5),
            decoration: ShapeDecoration(
              color: colors.surfaceContainer,
              shape: StadiumBorder(
                side: BorderSide(color: chip.mine ? colors.primary : Colors.transparent),
              ),
            ),
            child: Row(
              mainAxisSize: .min,
              spacing: 6,
              children: [
                if (picture != null)
                  Image.memory(picture, width: 18, height: 18)
                else
                  Text(chip.emoji.isEmpty ? ':${chip.name}:' : chip.emoji),
                Text(
                  '${chip.count}',
                  style: TextTheme.of(context).labelLarge!.copyWith(
                    fontWeight: chip.mine ? .w600 : .w400,
                    color: chip.mine ? colors.primary : null,
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

/// An image, in a box of its final shape from the start so nothing moves when
/// it loads.
class const AttachedImage(final ImageTile image, {super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final bytes = Core.of(context).image(image.fileId);
    final known = image.width > 0 && image.height > 0;
    return Padding(
      padding: const .only(top: 8, bottom: 4),
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 320, maxHeight: 240),
        child: AspectRatio(
          aspectRatio: known ? (image.width / image.height).clamp(.5, 4) : 4 / 3,
          child: ClipRSuperellipse(
            borderRadius: const .all(.circular(12)),
            child: ColoredBox(
              color: ColorScheme.of(context).surfaceContainer,
              child: bytes == null
                  ? null
                  : Image.memory(bytes, fit: .cover, semanticLabel: image.name),
            ),
          ),
        ),
      ),
    );
  }
}

/// A message's text.
class const Blocks(final List<RichBlock> blocks, {super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: .start,
    spacing: 6,
    children: [for (final block in blocks) _block(context, block)],
  );

  Widget _block(BuildContext context, RichBlock block) {
    final colors = ColorScheme.of(context);
    return switch (block) {
      RichBlock_Paragraph(:final spans) => SpanText(spans),
      RichBlock_Heading(:final level, :final spans) => Semantics(
        header: true,
        child: DefaultTextStyle.merge(
          style: TextStyle(
            fontSize: switch (level) {
              1 => 22,
              2 => 20,
              3 => 18,
              _ => 16,
            },
            fontWeight: .w700,
          ),
          child: SpanText(spans),
        ),
      ),
      RichBlock_Code(:final code) => Container(
        width: .infinity,
        decoration: ShapeDecoration(
          color: colors.surfaceContainer,
          shape: const RoundedSuperellipseBorder(borderRadius: .all(.circular(10))),
        ),
        child: SingleChildScrollView(
          scrollDirection: .horizontal,
          padding: const .all(12),
          child: Text(code, style: _mono.copyWith(fontSize: 13)),
        ),
      ),
      RichBlock_Quote(:final blocks) => Container(
        padding: const .only(left: 12),
        decoration: BoxDecoration(
          border: Border(left: BorderSide(color: colors.outlineVariant, width: 3)),
        ),
        child: Blocks(blocks),
      ),
      RichBlock_ListItem(:final depth, :final marker, :final spans) => Padding(
        padding: .only(left: depth * 20),
        child: Row(
          crossAxisAlignment: .start,
          spacing: 8,
          children: [
            Text(marker),
            Expanded(child: SpanText(spans)),
          ],
        ),
      ),
      RichBlock_Table(:final rows) => SingleChildScrollView(
        scrollDirection: .horizontal,
        child: Table(
          defaultColumnWidth: const IntrinsicColumnWidth(),
          border: .all(color: colors.outlineVariant),
          children: [
            for (final (index, row) in rows.indexed)
              TableRow(
                children: [
                  for (final cell in row)
                    Padding(
                      padding: const .symmetric(horizontal: 10, vertical: 6),
                      child: Text(
                        cell,
                        style: TextStyle(fontSize: 15, fontWeight: index == 0 ? .w600 : null),
                      ),
                    ),
                ],
              ),
          ],
        ),
      ),
      RichBlock_Rule() => const Divider(height: 12),
    };
  }
}

const _mono = TextStyle(fontFamily: 'Menlo', fontFamilyFallback: ['Roboto Mono', 'monospace']);

/// Runs of styled text, with links to tap and custom emoji in line.
class const SpanText(final List<Span> spans, {super.key}) extends StatefulWidget {
  @override
  State<SpanText> createState() => _SpanTextState();
}

class _SpanTextState extends State<SpanText> {
  final _links = <String, TapGestureRecognizer>{};

  @override
  void dispose() {
    for (final link in _links.values) {
      link.dispose();
    }
    super.dispose();
  }

  TapGestureRecognizer _link(String url) => _links.putIfAbsent(
    url,
    () => TapGestureRecognizer()
      ..onTap = () {
        if (Uri.tryParse(url) case final uri?) launchUrl(uri, mode: .externalApplication);
      },
  );

  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    final emoji = Core.of(context).customEmoji;
    return Text.rich(
      TextSpan(
        children: [
          for (final span in widget.spans)
            if (emoji[span.customEmoji] case final picture?)
              WidgetSpan(
                alignment: .middle,
                child: Image.memory(picture, width: 20, height: 20, semanticLabel: span.text),
              )
            else
              TextSpan(
                text: span.text,
                recognizer: switch (span.url) {
                  final url? => _link(url),
                  null => null,
                },
                style: (span.code ? _mono : const TextStyle()).copyWith(
                  fontSize: span.code ? 14 : null,
                  fontWeight: span.bold ? .w700 : (span.mention ? .w600 : null),
                  fontStyle: span.italic ? .italic : null,
                  decoration: span.strike ? .lineThrough : null,
                  color: span.mentionsMe
                      ? colors.onTertiaryContainer
                      : (span.url != null || span.mention ? colors.primary : null),
                  backgroundColor: span.mentionsMe
                      ? colors.tertiaryContainer
                      : (span.code ? colors.surfaceContainer : null),
                ),
              ),
        ],
      ),
    );
  }
}

const _quick = [
  ('👍', '+1'),
  ('✅', 'white_check_mark'),
  ('👀', 'eyes'),
  ('🎉', 'tada'),
  ('❤️', 'heart'),
];

/// What can be done with a message.
Future<void> showMessageMenu(
  BuildContext context,
  PostRow post, {
  required VoidCallback? onOpenThread,
}) => showModalBottomSheet<void>(
  context: context,
  showDragHandle: true,
  isScrollControlled: true,
  useSafeArea: true,
  sheetAnimationStyle: MediaQuery.reduceMotionOf(context) ? .noAnimation : null,
  builder: (context) {
    final colors = ColorScheme.of(context);
    void close(VoidCallback then) {
      Navigator.pop(context);
      then();
    }

    return SafeArea(
      child: SingleChildScrollView(
        child: Column(
          mainAxisSize: .min,
          children: [
            Padding(
              padding: const .fromLTRB(16, 0, 16, 12),
              child: Row(
                mainAxisAlignment: .spaceBetween,
                children: [
                  for (final (emoji, name) in _quick)
                    IconButton.filled(
                      tooltip: 'React with $emoji',
                      style: IconButton.styleFrom(
                        backgroundColor: colors.surfaceContainer,
                        fixedSize: const .square(52),
                      ),
                      onPressed: () =>
                          close(() => rust.toggleReaction(postId: post.id, name: name)),
                      icon: Text(
                        emoji,
                        textScaler: .noScaling,
                        style: const TextStyle(fontSize: 24),
                      ),
                    ),
                ],
              ),
            ),
            const Divider(),
            if (onOpenThread != null)
              ListTile(
                leading: const Icon(Icons.reply),
                title: const Text('Reply in thread'),
                onTap: () => close(onOpenThread),
              ),
            ListTile(
              leading: Icon(post.saved ? Icons.bookmark : Icons.bookmark_border),
              title: Text(post.saved ? 'Remove from saved' : 'Save message'),
              onTap: () => close(() => rust.setSaved(postId: post.id, saved: !post.saved)),
            ),
            if (post.source.isNotEmpty)
              ListTile(
                leading: const Icon(Icons.copy),
                title: const Text('Copy text'),
                onTap: () => close(() => Clipboard.setData(ClipboardData(text: post.source))),
              ),
          ],
        ),
      ),
    );
  },
);
