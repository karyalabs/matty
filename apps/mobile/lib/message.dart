import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'burn.dart';
import 'channels.dart';
import 'code.dart';
import 'core.dart';
import 'dates.dart';
import 'emoji.dart';
import 'files.dart';
import 'flag.dart';
import 'forward.dart';
import 'links.dart';
import 'lists.dart';
import 'own_links.dart';
import 'parts.dart';
import 'priority.dart';
import 'src/rust/api/actions.dart' as rust;
import 'src/rust/api/choices.dart' show OwnLink, newLinksIn;
import 'src/rust/api/rows.dart';
import 'versions.dart';

/// One message. Holding it opens its menu.
class const Message(
  final PostRow post, {
  super.key,
  required final bool showsAuthor,

  /// Null inside a thread, where there is nothing further to open.
  required final VoidCallback? onOpenThread,
  required final VoidCallback onEdit,
  required final VoidCallback onDelete,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    final text = TextTheme.of(context);
    final quiet = text.bodySmall!.copyWith(color: colors.onSurfaceVariant);
    final display = Core.of(context).me?.display;
    // Large text leaves no room for more than the name.
    final roomy = MediaQuery.textScalerOf(context).scale(16) < 24;
    final time = Moment(post.createdAt).time(context);
    final name = _author(
      context,
      Text(
        post.author,
        overflow: .ellipsis,
        style: text.bodyLarge!.copyWith(fontWeight: .w600),
      ),
    );
    final marks = [
      if (post.bot) const BotTag(),
      Text(time, style: quiet),
      if (post.burn != null && post.burn is! Burn_Concealed) BurnMark(post),
      if (post.saved)
        Icon(LucideIcons.bookmark, size: 14, color: colors.primary, semanticLabel: 'Saved'),
      if (post.pinned)
        Icon(LucideIcons.pin, size: 14, color: colors.onSurfaceVariant, semanticLabel: 'Pinned'),
    ];
    void menu() => showMessageMenu(
      context,
      post,
      onOpenThread: onOpenThread,
      onEdit: onEdit,
      onDelete: onDelete,
    );
    final message = InkWell(
      onLongPress: () {
        HapticFeedback.mediumImpact();
        menu();
      },
      child: Opacity(
        opacity: post.sending ? .5 : 1,
        child: Padding(
          padding: .fromLTRB(16, showsAuthor ? 14 : 2, 16, 2),
          child: Row(
            crossAxisAlignment: .start,
            spacing: 10,
            children: [
              if (showsAuthor)
                _author(
                  context,
                  Avatar(userId: post.userId, name: post.author, webhook: post.webhook),
                )
              else
                const SizedBox(width: 36),
              Expanded(
                child: Column(
                  crossAxisAlignment: .start,
                  children: [
                    if (post.replyTo case final root?)
                      Semantics(
                        container: true,
                        button: true,
                        child: InkWell(
                          onTap: onOpenThread,
                          child: Container(
                            constraints: const BoxConstraints(minHeight: 44),
                            alignment: .centerLeft,
                            child: Text.rich(
                              TextSpan(
                                children: [
                                  const TextSpan(text: 'Replied to '),
                                  if (root.bot) BotTag.span,
                                  TextSpan(
                                    text:
                                        '${root.author}: '
                                        '${root.text.isEmpty ? 'Attachment' : root.text}',
                                  ),
                                ],
                              ),
                              maxLines: 1,
                              overflow: .ellipsis,
                              style: quiet,
                            ),
                          ),
                        ),
                      ),
                    if (showsAuthor && roomy)
                      Row(
                        crossAxisAlignment: .baseline,
                        textBaseline: .alphabetic,
                        spacing: 8,
                        children: [
                          Flexible(child: name),
                          ...marks,
                        ],
                      )
                    else if (showsAuthor) ...[
                      name,
                      Wrap(spacing: 8, crossAxisAlignment: .center, children: marks),
                    ],
                    if (post.hidden case final why?)
                      InkWell(
                        onTap: () => rust.showHidden(postId: post.id),
                        child: Padding(
                          padding: const .symmetric(vertical: 6),
                          child: Text.rich(
                            TextSpan(
                              text: switch (why) {
                                .person => 'Message from someone you hid. ',
                                .word => 'Message with a muted word. ',
                              },
                              children: [
                                TextSpan(
                                  text: 'Show',
                                  style: TextStyle(color: colors.primary, fontWeight: .w600),
                                ),
                              ],
                            ),
                            style: quiet,
                          ),
                        ),
                      )
                    else if (post.burn is Burn_Concealed)
                      ConcealedMessage(post)
                    else ...[
                      if (post.autoReply) const AutoReplyTag(),
                      if (post.priority case final priority?) PriorityTag(priority),
                      if (post.aiGenerated case final by?)
                        Row(
                          spacing: 6,
                          children: [
                            Icon(LucideIcons.sparkles, size: 14, color: colors.onSurfaceVariant),
                            Expanded(
                              child: Text(
                                by.isEmpty ? 'AI-generated' : 'AI-generated, posted by @$by',
                                style: quiet,
                              ),
                            ),
                          ],
                        ),
                      DefaultTextStyle.merge(
                        style: text.bodyLarge!.copyWith(
                          color: post.system ? colors.onSurfaceVariant : null,
                        ),
                        child: Blocks(post.blocks),
                      ),
                      if (post.edited)
                        // The menu has it too, for those who cannot hit this.
                        GestureDetector(
                          excludeFromSemantics: true,
                          onTap: post.hasVersions ? () => openVersions(context, post) : null,
                          child: Padding(
                            padding: const .only(right: 24),
                            child: Text('Edited', style: quiet),
                          ),
                        ),
                      if (post.images.isNotEmpty) AttachedImages(post.images),
                      for (final file in post.files) AttachedFile(file),
                      for (final card in post.cards) IntegrationCard(card, post: post),
                      if (post.meeting case Meeting(:final service, :final url))
                        Padding(
                          padding: const .only(top: 4),
                          child: OutlinedButton.icon(
                            onPressed: () => followLink(context, url, disguise: null),
                            icon: const Icon(LucideIcons.video, size: 18),
                            label: Text('Join $service meeting'),
                          ),
                        ),
                      if (post.preview case final preview?)
                        // A quoted message is no link to another page.
                        if (preview is! Preview_Quote && (display?.collapsePreviews ?? false))
                          ClosedPreview(preview)
                        else
                          LinkPreview(preview),
                      if (post.acks case final acks?) _Acknowledgements(acks, post: post),
                      if (post.failed case final reason?)
                        Row(
                          spacing: 8,
                          children: [
                            Expanded(
                              child: Text(
                                'Not sent. $reason',
                                style: text.bodySmall!.copyWith(color: colors.error),
                              ),
                            ),
                            TextButton(
                              onPressed: () => rust.retryMessage(postId: post.id),
                              child: const Text('Try again'),
                            ),
                          ],
                        ),
                      if (post.toAdd.isNotEmpty)
                        Row(
                          spacing: 8,
                          children: [
                            Expanded(
                              child: Text(
                                'People you add can read all of the channel’s messages.',
                                style: quiet,
                              ),
                            ),
                            TextButton(
                              onPressed: () {
                                rust.addMentioned(postId: post.id);
                                Core.read(context).dismiss(post.id);
                              },
                              child: const Text('Add'),
                            ),
                          ],
                        ),
                      if (post.private)
                        Row(
                          spacing: 8,
                          children: [
                            Expanded(child: Text('Only visible to you', style: quiet)),
                            TextButton(
                              onPressed: () => Core.read(context).dismiss(post.id),
                              child: const Text('Dismiss'),
                            ),
                          ],
                        ),
                      if (post.reactions.isNotEmpty)
                        Wrap(
                          spacing: 6,
                          children: [for (final chip in post.reactions) Reaction(chip, post: post)],
                        ),
                      if (onOpenThread != null && post.replies > 0)
                        Semantics(
                          container: true,
                          button: true,
                          child: InkWell(
                            onTap: onOpenThread,
                            child: Container(
                              constraints: const BoxConstraints(minHeight: 44),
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
                  ],
                ),
              ),
            ],
          ),
        ),
      ),
    );
    // The eye has the name above for a message that follows another, and a
    // finger can hold it.
    return Semantics(
      container: true,
      label: switch (showsAuthor) {
        true => null,
        false when post.author.isEmpty => time,
        false => '${post.author}, $time',
      },
      customSemanticsActions: {const CustomSemanticsAction(label: 'Message actions'): menu},
      child: message,
    );
  }

  /// The picture or the name of who wrote it, which says more about them. A
  /// screen reader has that in the menu.
  Widget _author(BuildContext context, Widget child) => GestureDetector(
    excludeFromSemantics: true,
    onTap: switch (post) {
      PostRow(webhook: _?) => () => showWebhook(context, post),
      PostRow(system: false, mine: false) => () => showAuthor(context, post),
      _ => null,
    },
    child: child,
  );
}

/// Who wrote a message, once the phone knows them.
void showAuthor(BuildContext context, PostRow post) {
  if (rust.people(userIds: [post.userId]) case [final person]) showPerson(context, person);
}

/// Under a message that asks for it: a button to acknowledge it, and who did.
class const _Acknowledgements(final Acknowledgements acks, {required final PostRow post})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    final quiet = TextTheme.of(context).bodySmall!.copyWith(color: colors.onSurfaceVariant);
    final others = acks.by.length - (acks.mine ? 1 : 0);
    final done = switch (acks.mine) {
      true when others == 0 => 'Acknowledged by you',
      true => 'Acknowledged by you and $others other${others == 1 ? '' : 's'}',
      false => 'Acknowledged by $others ${others == 1 ? 'person' : 'people'}',
    };
    final Acknowledgements(:waiting) = acks;
    final more = waiting.length - 3;
    return Column(
      crossAxisAlignment: .start,
      children: [
        // The count goes below the button only when text is large.
        Wrap(
          spacing: 12,
          crossAxisAlignment: .center,
          children: [
            if (acks.canAcknowledge)
              Padding(
                padding: const .symmetric(vertical: 4),
                child: OutlinedButton.icon(
                  onPressed: () {
                    HapticFeedback.selectionClick();
                    rust.acknowledge(postId: post.id, acknowledged: true);
                  },
                  icon: const Icon(LucideIcons.check, size: 20),
                  label: const Text('Acknowledge'),
                ),
              ),
            if (acks.by.isNotEmpty)
              Semantics(
                button: true,
                child: InkWell(
                  onTap: () => _showAcknowledgements(context, post.id, acks),
                  child: ConstrainedBox(
                    constraints: const BoxConstraints(minHeight: 44),
                    child: Row(
                      mainAxisSize: .min,
                      spacing: 6,
                      children: [
                        if (acks.mine)
                          Icon(LucideIcons.circleCheck, size: 20, color: colors.primary),
                        Flexible(
                          child: Text(
                            // There is no room for more beside the button.
                            acks.canAcknowledge ? '$others acknowledged' : done,
                            semanticsLabel: done,
                            style: quiet,
                          ),
                        ),
                      ],
                    ),
                  ),
                ),
              ),
          ],
        ),
        if (waiting.isNotEmpty)
          Text(
            'Waiting for ${waiting.take(3).join(', ')}${more > 0 ? ' and $more more' : ''}',
            style: quiet,
          )
        else if (post.mine && acks.by.isEmpty)
          Text('You asked for acknowledgements. There are none yet.', style: quiet),
      ],
    );
  }
}

/// Who acknowledged a message. The user can take theirs back for a while.
Future<void> _showAcknowledgements(BuildContext context, String postId, Acknowledgements acks) {
  final people = rust.people(userIds: acks.by);
  return showModalBottomSheet<void>(
    context: context,
    useSafeArea: true,
    isScrollControlled: true,
    sheetAnimationStyle: MediaQuery.reduceMotionOf(context) ? .noAnimation : null,
    builder: (context) => SafeArea(
      child: Column(
        mainAxisSize: .min,
        children: [
          const SheetHandle(),
          Semantics(
            header: true,
            child: Text('Acknowledged by', style: TextTheme.of(context).titleMedium),
          ),
          Flexible(
            child: ListView.builder(
              shrinkWrap: true,
              itemCount: people.length,
              itemBuilder: (_, index) => PersonTile(people[index]),
            ),
          ),
          if (DateTime.now().millisecondsSinceEpoch < acks.undoUntil) ...[
            const Divider(),
            SheetAction(
              LucideIcons.undo2,
              'Remove your acknowledgement',
              onTap: () {
                Navigator.pop(context);
                rust.acknowledge(postId: postId, acknowledged: false);
              },
            ),
          ],
        ],
      ),
    ),
  );
}

/// Who made the integration that posted a message. Its maker did not write it,
/// so there is no way to them from here.
Future<void> showWebhook(BuildContext context, PostRow post) => showModalBottomSheet<void>(
  context: context,
  useSafeArea: true,
  isScrollControlled: true,
  sheetAnimationStyle: MediaQuery.reduceMotionOf(context) ? .noAnimation : null,
  builder: (context) {
    final text = TextTheme.of(context);
    final webhook = post.webhook!;
    return SafeArea(
      child: SingleChildScrollView(
        padding: const .only(bottom: 16),
        child: Column(
          mainAxisSize: .min,
          children: [
            const SheetHandle(),
            ListTile(
              minTileHeight: 60,
              leading: Avatar(userId: post.userId, name: post.author, webhook: webhook, size: 40),
              title: Row(
                spacing: 8,
                children: [
                  Flexible(child: Text(post.author, style: text.bodyLarge)),
                  const BotTag(),
                ],
              ),
              subtitle: Text(
                webhook.madeBy.isEmpty
                    ? 'An integration posted this.'
                    : 'An integration made by @${webhook.madeBy} posted this.',
              ),
            ),
          ],
        ),
      ),
    );
  },
);

/// An emoji under a message. A tap adds the user's own, or takes it back.
class const Reaction(final ReactionChip chip, {super.key, required final PostRow post})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    final scaler = MediaQuery.textScalerOf(context);
    final picture = chip.custom ? Core.of(context).customEmoji[chip.name] : null;
    final onTap = post.canReact
        ? () {
            HapticFeedback.selectionClick();
            rust.toggleReaction(postId: post.id, name: chip.name);
          }
        : null;
    return Semantics(
      container: true,
      button: post.canReact,
      selected: chip.mine,
      onTap: onTap,
      label: '${chip.name.replaceAll('_', ' ')}, ${chip.count}',
      excludeSemantics: true,
      child: InkWell(
        onTap: onTap,
        child: Padding(
          padding: const .symmetric(vertical: 7),
          child: Container(
            height: scaler.scale(30),
            padding: const .symmetric(horizontal: 10),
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
                  Image.memory(picture, width: scaler.scale(18), height: scaler.scale(18))
                else
                  Text.rich(
                    TextSpan(
                      children: emojiSized(
                        chip.emoji.isEmpty ? ':${chip.name}:' : chip.emoji,
                        TextTheme.of(context).labelLarge!,
                      ),
                    ),
                  ),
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

/// The pictures written into a message's text.
Iterable<ImageTile> writtenImages(List<RichBlock> blocks) => blocks.expand(
  (block) => switch (block) {
    RichBlock_Pictures(:final pictures) => pictures.map((picture) => picture.image),
    RichBlock_Quote(:final blocks) => writtenImages(blocks),
    _ => const [],
  },
);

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
      RichBlock_Code(:final code, :final language) => Container(
        width: .infinity,
        decoration: ShapeDecoration(
          color: colors.surfaceContainer,
          shape: const RoundedSuperellipseBorder(borderRadius: .all(.circular(10))),
        ),
        child: SingleChildScrollView(
          scrollDirection: .horizontal,
          padding: const .all(12),
          child: CodeText(code, language: language),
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
          // Long words in a cell break instead of taking the table away.
          defaultColumnWidth: const MinColumnWidth(IntrinsicColumnWidth(), FixedColumnWidth(280)),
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
      RichBlock_Pictures(:final pictures) => Wrap(
        spacing: 8,
        children: [
          for (final (index, WrittenPicture(:image, :url, :disguise)) in pictures.indexed)
            AttachedImage(
              image,
              onTap: () => url != null
                  ? followLink(context, url, disguise: disguise)
                  : Navigator.push(
                      context,
                      MaterialPageRoute<void>(
                        fullscreenDialog: true,
                        builder: (_) =>
                            ImageScreen([for (final picture in pictures) picture.image], index),
                      ),
                    ),
            ),
        ],
      ),
      RichBlock_Rule() => const Divider(height: 12),
    };
  }
}

final _emoji = RegExp(
  // The lint does not know Unicode properties.
  // ignore: valid_regexps
  r'(?:\p{Regional_Indicator}{2}|(?:\p{Emoji_Presentation}|\p{Emoji}(?=\ufe0f|\p{Emoji_Modifier}))'
  r'(?:\p{Emoji_Modifier}|\ufe0f|\u20e3|\u200d\p{Emoji})*)+',
  unicode: true,
);

/// [text] with its emoji as large as iPhone draws them. In small text it
/// draws them a quarter larger than the letters; Flutter leaves the room for
/// that and draws them small, with a hole after each.
List<TextSpan> emojiSized(String text, TextStyle style, {GestureRecognizer? recognizer}) {
  final size = style.fontSize!;
  if (defaultTargetPlatform != .iOS || size > 17) {
    return [TextSpan(text: text, recognizer: recognizer)];
  }
  final large = TextStyle(fontSize: size * 1.25, letterSpacing: -2);
  final spans = <TextSpan>[];
  text.splitMapJoin(
    _emoji,
    onMatch: (match) {
      spans.add(TextSpan(text: match[0], style: large, recognizer: recognizer));
      return '';
    },
    onNonMatch: (rest) {
      if (rest.isNotEmpty) spans.add(TextSpan(text: rest, recognizer: recognizer));
      return '';
    },
  );
  return spans;
}

/// Code in a message or a file.
const mono = TextStyle(fontFamily: 'Menlo', fontFamilyFallback: ['Roboto Mono', 'monospace']);

/// Runs of styled text, with links to tap and custom emoji in line.
class const SpanText(
  final List<Span> spans, {
  super.key,
  final int? maxLines,

  /// Whether its links are, too.
  final bool underlined = false,
}) extends StatefulWidget {
  @override
  State<SpanText> createState() => _SpanTextState();
}

class _SpanTextState extends State<SpanText> {
  /// By address, and by the site its text names if that is another one.
  final _links = <(String, String?), TapGestureRecognizer>{};

  @override
  void dispose() {
    for (final link in _links.values) {
      link.dispose();
    }
    super.dispose();
  }

  TapGestureRecognizer _link(String url, Disguise? disguise) => _links.putIfAbsent((
    url,
    disguise?.shown,
  ), () => TapGestureRecognizer()..onTap = () => followLink(context, url, disguise: disguise));

  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    final emoji = Core.of(context).customEmoji;
    final base = DefaultTextStyle.of(context).style;
    return Text.rich(
      // Every line the same height, with emoji or without.
      strutStyle: .fromTextStyle(base, forceStrutHeight: true),
      maxLines: widget.maxLines,
      overflow: widget.maxLines == null ? null : .ellipsis,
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
                // On each piece: spans do not pass a tap down.
                children: emojiSized(
                  span.text,
                  base,
                  recognizer: switch (span.url) {
                    final url? => _link(url, span.disguise),
                    null => null,
                  },
                ),
                style: (span.code ? mono : const TextStyle()).copyWith(
                  fontSize: span.code ? 14 : null,
                  fontWeight: span.bold ? .w700 : (span.mention ? .w600 : null),
                  fontStyle: span.italic ? .italic : null,
                  decoration: span.strike
                      ? .lineThrough
                      : (widget.underlined && span.url != null ? .underline : null),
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

/// Asks for a moment later today, tomorrow or another day.
Future<DateTime?> pickLater(BuildContext context, {required String title}) {
  final now = DateTime.now();
  return pickMoment(
    context,
    title: title,
    choices: [
      (now.add(const Duration(minutes: 30)), 'In 30 minutes'),
      (now.add(const Duration(hours: 1)), 'In 1 hour'),
      (now.add(const Duration(hours: 2)), 'In 2 hours'),
      (
        DateTime(now.year, now.month, now.day + 1, 9),
        'Tomorrow at ${const TimeOfDay(hour: 9, minute: 0).format(context)}',
      ),
    ],
  );
}

/// Asks when the server should remind the user of a message.
Future<void> remind(BuildContext context, String postId) async {
  final at = await pickLater(context, title: 'Remind me');
  if (at == null) return;
  rust.remindMe(postId: postId, at: at.millisecondsSinceEpoch ~/ 1000);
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
  required VoidCallback onEdit,
  required VoidCallback onDelete,
}) {
  final screen = lasting(context);
  final account = Core.read(screen).account;
  final sent = !post.sending && post.failed == null && !post.private;
  final newLinks = sent ? newLinksIn(postId: post.id) : const <OwnLink>[];
  return showModalBottomSheet<void>(
    context: screen,
    isScrollControlled: true,
    useSafeArea: true,
    sheetAnimationStyle: MediaQuery.reduceMotionOf(screen) ? .noAnimation : null,
    builder: (context) {
      final colors = ColorScheme.of(context);
      void close(VoidCallback then) {
        Navigator.pop(context);
        then();
      }

      void flag() {
        final form = rust.flagForm();
        if (form == null) return;
        Navigator.push(screen, MaterialPageRoute<void>(builder: (_) => FlagScreen(post, form)));
      }

      void copy(String text, String done) {
        Clipboard.setData(ClipboardData(text: text));
        ScaffoldMessenger.of(screen).showSnackBar(SnackBar(content: Text(done)));
      }

      return SafeArea(
        child: SingleChildScrollView(
          child: Column(
            mainAxisSize: .min,
            children: [
              const SheetHandle(),
              if (sent && post.canReactAnew)
                Padding(
                  padding: const .fromLTRB(16, 6, 16, 12),
                  child: Row(
                    mainAxisAlignment: .spaceBetween,
                    children: [
                      for (final (emoji, name) in _quick)
                        IconButton.filled(
                          tooltip: 'React with $emoji',
                          style: IconButton.styleFrom(
                            backgroundColor: colors.surfaceContainer,
                            fixedSize: const .square(48),
                          ),
                          onPressed: () =>
                              close(() => rust.toggleReaction(postId: post.id, name: name)),
                          icon: Text(
                            emoji,
                            textScaler: .noScaling,
                            style: const TextStyle(fontSize: 24),
                          ),
                        ),
                      IconButton.filled(
                        tooltip: 'More emoji',
                        style: IconButton.styleFrom(
                          backgroundColor: colors.surfaceContainer,
                          foregroundColor: colors.onSurfaceVariant,
                          fixedSize: const .square(48),
                        ),
                        onPressed: () => close(() async {
                          final choice = await pickEmoji(screen);
                          if (choice != null) {
                            await rust.toggleReaction(postId: post.id, name: choice.name);
                          }
                        }),
                        icon: const Icon(LucideIcons.smile),
                      ),
                    ],
                  ),
                ),
              if (sent && post.canReactAnew) const Divider(),
              for (final (icon, label, act) in [
                if (post.failed != null)
                  (LucideIcons.rotateCw, 'Try again', () => rust.retryMessage(postId: post.id)),
                if (sent && onOpenThread != null)
                  (LucideIcons.reply, 'Reply in thread', onOpenThread),
                if (sent) (LucideIcons.forward, 'Forward', () => forwardMessage(screen, post.id)),
                if (post.canEdit) (LucideIcons.pencil, 'Edit message', onEdit),
                if (post.moves case final what?)
                  (
                    LucideIcons.cornerUpRight,
                    what == .thread ? 'Move thread' : 'Move to another channel',
                    () => moveMessage(screen, post, what),
                  ),
                if (post.hasVersions)
                  (LucideIcons.history, 'View edit history', () => openVersions(screen, post)),
                if (post.canRemovePreview)
                  (
                    LucideIcons.unlink,
                    'Remove link preview',
                    () => rust.removeLinkPreview(postId: post.id),
                  ),
                if (sent)
                  (
                    post.saved ? LucideIcons.bookmarkMinus : LucideIcons.bookmark,
                    post.saved ? 'Remove from saved' : 'Save message',
                    () => rust.setSaved(postId: post.id, saved: !post.saved),
                  ),
                if (sent)
                  (LucideIcons.mail, 'Mark as unread', () => rust.markUnread(postId: post.id)),
                // The server sends the reminder.
                if (sent && Core.read(screen).accounts.current != null)
                  (LucideIcons.alarmClock, 'Remind me', () => remind(screen, post.id)),
                if (post.source.isNotEmpty)
                  (LucideIcons.copy, 'Copy text', () => copy(post.source, 'Text copied')),
                if (sent)
                  (
                    LucideIcons.link,
                    'Copy link',
                    () => copy(rust.linkTo(postId: post.id), 'Link copied'),
                  ),
                if (newLinks.isNotEmpty)
                  (
                    LucideIcons.link2,
                    'Add to my links',
                    () => keepOneOf(screen, account, newLinks),
                  ),
                if (sent && post.canPin)
                  (
                    post.pinned ? LucideIcons.pinOff : LucideIcons.pin,
                    post.pinned ? 'Unpin from channel' : 'Pin to channel',
                    () => rust.setPinned(postId: post.id, pinned: !post.pinned),
                  ),
                if (post.webhook == null && !post.mine && !post.system && !post.private)
                  (LucideIcons.user, 'View profile', () => showAuthor(screen, post)),
                if (post.webhook != null)
                  (LucideIcons.webhook, 'About this integration', () => showWebhook(screen, post)),
                if (post.private)
                  (LucideIcons.x, 'Dismiss', () => Core.read(screen).dismiss(post.id)),
                if (post.burn is Burn_Revealed)
                  (LucideIcons.flame, 'Delete for me now', () => burnNow(screen, post)),
                if (post.canDelete) (LucideIcons.trash2, 'Delete message', onDelete),
                if (post.canFlag) (LucideIcons.triangleAlert, 'Quarantine for Review', flag),
              ])
                SheetAction(
                  icon,
                  label,
                  danger: act == onDelete || act == flag,
                  onTap: () => close(act),
                ),
            ],
          ),
        ),
      );
    },
  );
}
