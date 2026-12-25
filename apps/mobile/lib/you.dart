import 'dart:async';

import 'package:flutter/services.dart';
import 'package:image_picker/image_picker.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'core.dart';
import 'dates.dart';
import 'emoji.dart';
import 'files.dart';
import 'form.dart';
import 'parts.dart';
import 'servers.dart';
import 'sign_in.dart';
import 'security.dart';
import 'src/rust/api/rows.dart';
import 'src/rust/api/you.dart' as rust;

/// The signed-in user, how others see them, and the app's settings.
class const YouTab({super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final core = Core.of(context);
    final text = TextTheme.of(context);
    void open(Widget screen) =>
        Navigator.push(context, MaterialPageRoute<void>(builder: (_) => screen));
    return Scaffold(
      appBar: AppBar(title: Text('You', style: text.headlineMedium)),
      body: switch (core.me) {
        null => null,
        final me => ListView(
          padding: const .only(bottom: 16),
          children: [
            Padding(
              padding: const .fromLTRB(16, 8, 16, 16),
              child: MergeSemantics(
                child: Row(
                  spacing: 14,
                  children: [
                    PresenceAvatar(userId: me.id, name: me.name, presence: me.presence, size: 56),
                    Expanded(
                      child: Column(
                        crossAxisAlignment: .start,
                        children: [
                          Text(me.name, style: text.titleLarge),
                          Text(
                            '@${me.username}',
                            style: text.bodyMedium!.copyWith(
                              color: ColorScheme.of(context).onSurfaceVariant,
                            ),
                          ),
                        ],
                      ),
                    ),
                  ],
                ),
              ),
            ),
            const Divider(),
            if (me.hasStatuses) _StatusRow(me.status, onTap: () => open(StatusScreen(me.status))),
            _Row(
              LucideIcons.circleDot,
              'Availability',
              value: presenceWord(me.presence),
              onTap: () => _pickPresence(context, me.presence),
            ),
            const Divider(),
            _Row(LucideIcons.userRoundPen, 'Edit profile', onTap: () => open(ProfileScreen(me))),
            // The demo has neither a password nor devices.
            if (core.accounts.current != null)
              _Row(LucideIcons.shieldCheck, 'Security', onTap: () => open(const SecurityScreen())),
            ValueListenableBuilder(
              valueListenable: core.appearance,
              builder: (context, appearance, _) => _Row(
                LucideIcons.sunMoon,
                'Appearance',
                value: _appearances.firstWhere((choice) => choice.$1 == appearance).$2,
                onTap: () => _pickAppearance(context, appearance),
              ),
            ),
            const Divider(),
            _Row(
              LucideIcons.server,
              'Server',
              value: me.server,
              // The demo has none.
              onTap: core.accounts.current == null ? null : () => open(const ServersScreen()),
            ),
            const SignOutRow(),
          ],
        ),
      },
    );
  }
}

const _appearances = [
  (ThemeMode.system, 'Same as phone'),
  (ThemeMode.light, 'Light'),
  (ThemeMode.dark, 'Dark'),
];

Future<void> _pickAppearance(BuildContext context, ThemeMode now) async {
  final core = Core.read(context);
  final mode = await pickOne(context, title: 'Appearance', choices: _appearances, chosen: now);
  if (mode != null) core.setAppearance(mode);
}

Future<void> _pickPresence(BuildContext context, Presence? now) async {
  final presence = await pickOne(
    context,
    title: 'Availability',
    choices: [for (final presence in Presence.values) (presence, presenceWord(presence)!)],
    chosen: now,
  );
  if (presence == null || !context.mounted) return;
  if (presence != .busy) return rust.setPresence(presence: presence);
  final today = DateTime.now();
  Duration? after(int minutes) => Duration(minutes: minutes);
  final length = await pickOne(
    context,
    title: 'Do not disturb',
    choices: [
      (Duration.zero, 'Until I turn it off'),
      (after(30), 'For 30 minutes'),
      (after(60), 'For 1 hour'),
      (after(120), 'For 2 hours'),
      (DateTime(today.year, today.month, today.day + 1, 9).difference(today), 'Until tomorrow'),
    ],
  );
  if (length == null) return;
  await rust.setPresence(
    presence: presence,
    busyUntil: length == .zero ? null : DateTime.now().add(length).millisecondsSinceEpoch,
  );
}

/// A line of the You tab: what it is, and how it is set.
class const _Row(
  final IconData icon,
  final String label, {
  final String? value,
  final VoidCallback? onTap,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final quiet = ColorScheme.of(context).onSurfaceVariant;
    final text = TextTheme.of(context);
    return Semantics(
      container: true,
      button: onTap != null,
      child: InkWell(
        onTap: onTap,
        child: Container(
          constraints: const BoxConstraints(minHeight: 52),
          padding: const .symmetric(horizontal: 16, vertical: 8),
          child: Row(
            spacing: 12,
            children: [
              Icon(icon, size: 20, color: quiet),
              Expanded(
                // The value goes below its label when both do not fit.
                child: Wrap(
                  alignment: .spaceBetween,
                  crossAxisAlignment: .center,
                  spacing: 12,
                  children: [
                    Text(label, style: text.bodyLarge),
                    if (value case final value?)
                      Text(value, style: text.bodyMedium!.copyWith(color: quiet)),
                  ],
                ),
              ),
              if (onTap != null) Icon(LucideIcons.chevronRight, size: 18, color: quiet),
            ],
          ),
        ),
      ),
    );
  }
}

/// The custom status, or what sets one.
class const _StatusRow(final StatusLine? status, {required final VoidCallback onTap})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final status = switch (this.status) {
      StatusLine(:final until) when until > 0 && until < DateTime.now().millisecondsSinceEpoch =>
        null,
      final status => status,
    };
    if (status == null) return _Row(LucideIcons.smilePlus, 'Set a status', onTap: onTap);
    final text = TextTheme.of(context);
    final quiet = ColorScheme.of(context).onSurfaceVariant;
    return Semantics(
      container: true,
      button: true,
      child: InkWell(
        onTap: onTap,
        child: Container(
          constraints: const BoxConstraints(minHeight: 52),
          padding: const .only(left: 16, right: 3),
          child: Row(
            spacing: 12,
            children: [
              EmojiGlyph(name: status.name, emoji: status.emoji, size: 18),
              Expanded(
                child: Padding(
                  padding: const .symmetric(vertical: 8),
                  child: Column(
                    crossAxisAlignment: .start,
                    children: [
                      Text(status.text.isEmpty ? 'Status' : status.text, style: text.bodyLarge),
                      if (status.until > 0)
                        Text(
                          'Until ${Moment(status.until).end(context)}',
                          style: text.bodySmall!.copyWith(color: quiet),
                        ),
                    ],
                  ),
                ),
              ),
              IconButton(
                tooltip: 'Clear status',
                onPressed: rust.clearStatus,
                icon: Icon(LucideIcons.x, size: 18, color: quiet),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

const _clears = [
  (ClearAfter.never, 'Don’t clear'),
  (ClearAfter.halfHour, '30 minutes'),
  (ClearAfter.hour, '1 hour'),
  (ClearAfter.fourHours, '4 hours'),
  (ClearAfter.today, 'Today'),
  (ClearAfter.week, 'This week'),
];

/// When a status set now clears.
DateTime? _end(ClearAfter clear) {
  final now = DateTime.now();
  DateTime endOf(int day) => .new(now.year, now.month, day, 23, 59, 59);
  return switch (clear) {
    .never => null,
    .halfHour => now.add(const Duration(minutes: 30)),
    .hour => now.add(const Duration(hours: 1)),
    .fourHours => now.add(const Duration(hours: 4)),
    .today => endOf(now.day),
    .week => endOf(now.day + DateTime.sunday - now.weekday),
  };
}

/// The same ones Mattermost's own apps offer.
const _suggestions = [
  ('calendar', '📆', 'In a meeting', ClearAfter.hour),
  ('hamburger', '🍔', 'Out for lunch', ClearAfter.halfHour),
  ('sneezing_face', '🤧', 'Out sick', ClearAfter.today),
  ('house', '🏠', 'Working from home', ClearAfter.today),
  ('palm_tree', '🌴', 'On a vacation', ClearAfter.week),
];

/// Sets the user's custom status.
class const StatusScreen(final StatusLine? now, {super.key}) extends StatefulWidget {
  @override
  State<StatusScreen> createState() => _StatusScreenState();
}

class _StatusScreenState extends State<StatusScreen> {
  late final _text = TextEditingController(text: widget.now?.text);

  /// The emoji's name and character.
  late (String, String) _emoji = switch (widget.now) {
    StatusLine(:final name, :final emoji) => (name, emoji),
    null => ('speech_balloon', '💬'),
  };
  ClearAfter _clear = .today;

  @override
  void dispose() {
    _text.dispose();
    super.dispose();
  }

  Future<void> _pickEmoji() async {
    final choice = await pickEmoji(context);
    if (choice != null && mounted) {
      setState(() => _emoji = (choice.name, choice.emoji));
    }
  }

  Future<void> _pickClear() async {
    final clear = await pickOne(context, title: 'Clear after', choices: _clears, chosen: _clear);
    if (clear != null && mounted) setState(() => _clear = clear);
  }

  void _save() {
    rust.setStatus(
      emoji: _emoji.$1,
      text: _text.text,
      clear: _clear,
      until: _end(_clear)?.millisecondsSinceEpoch,
    );
    Navigator.pop(context);
  }

  @override
  Widget build(BuildContext context) {
    final text = TextTheme.of(context);
    return Scaffold(
      appBar: AppBar(
        titleSpacing: 0,
        title: const Text('Set a status'),
        bottom: const BarLine(),
        actions: [
          ValueListenableBuilder(
            valueListenable: _text,
            builder: (context, value, _) =>
                BarButton('Save', onPressed: value.text.trim().isEmpty ? null : _save),
          ),
        ],
      ),
      body: ListView(
        keyboardDismissBehavior: .onDrag,
        padding: const .symmetric(vertical: 12),
        children: [
          Padding(
            padding: const .symmetric(horizontal: 16),
            child: Row(
              spacing: 8,
              children: [
                IconButton.filled(
                  tooltip: 'Choose an emoji',
                  style: IconButton.styleFrom(
                    backgroundColor: ColorScheme.of(context).surfaceContainer,
                    fixedSize: const .square(44),
                    shape: const RoundedSuperellipseBorder(borderRadius: .all(.circular(10))),
                  ),
                  onPressed: _pickEmoji,
                  icon: EmojiGlyph(name: _emoji.$1, emoji: _emoji.$2, size: 24),
                ),
                Expanded(
                  child: TextField(
                    controller: _text,
                    maxLength: 100,
                    textCapitalization: .sentences,
                    textInputAction: .done,
                    decoration: const InputDecoration(
                      hintText: 'What’s your status?',
                      counterText: '',
                      contentPadding: .symmetric(horizontal: 12, vertical: 11),
                      border: OutlineInputBorder(
                        borderRadius: .all(.circular(10)),
                        borderSide: .none,
                      ),
                    ),
                  ),
                ),
              ],
            ),
          ),
          const SizedBox(height: 8),
          _Row(
            LucideIcons.clock,
            'Clear after',
            value: _clears.firstWhere((choice) => choice.$1 == _clear).$2,
            onTap: _pickClear,
          ),
          const Divider(),
          Padding(
            padding: const .fromLTRB(16, 16, 16, 4),
            child: Semantics(
              header: true,
              child: Text(
                'Suggestions',
                style: text.labelLarge!.copyWith(color: ColorScheme.of(context).onSurfaceVariant),
              ),
            ),
          ),
          for (final (name, emoji, label, clear) in _suggestions)
            Semantics(
              container: true,
              button: true,
              child: InkWell(
                onTap: () => setState(() {
                  _emoji = (name, emoji);
                  _clear = clear;
                  _text.text = label;
                }),
                child: Container(
                  constraints: const BoxConstraints(minHeight: 52),
                  padding: const .symmetric(horizontal: 16, vertical: 8),
                  child: Row(
                    spacing: 12,
                    children: [
                      EmojiGlyph(name: name, emoji: emoji, size: 18),
                      Expanded(child: Text(label, style: text.bodyLarge)),
                    ],
                  ),
                ),
              ),
            ),
        ],
      ),
    );
  }
}

enum _Picture { photos, camera, none }

const _managed = 'Your sign-in service manages this. Change it there.';

/// Changes the user's picture, name and title.
class const ProfileScreen(final Me me, {super.key}) extends StatefulWidget {
  @override
  State<ProfileScreen> createState() => _ProfileScreenState();
}

class _ProfileScreenState extends State<ProfileScreen> {
  late final Profile _before = widget.me.profile;
  late final _firstName = TextEditingController(text: _before.firstName);
  late final _lastName = TextEditingController(text: _before.lastName);
  late final _nickname = TextEditingController(text: _before.nickname);
  late final _position = TextEditingController(text: _before.position);

  /// A new picture is on its way.
  bool _sending = false;

  @override
  void dispose() {
    for (final field in [_firstName, _lastName, _nickname, _position]) {
      field.dispose();
    }
    super.dispose();
  }

  void _save() {
    final profile = Profile(
      firstName: _firstName.text,
      lastName: _lastName.text,
      nickname: _nickname.text,
      position: _position.text,
    );
    if (profile != _before) rust.setProfile(profile: profile);
    Navigator.pop(context);
  }

  /// Changes the picture at once, apart from Save.
  Future<void> _changePicture(Me me) async {
    final core = Core.read(context);
    final choice = await pickOne(
      context,
      title: 'Your picture',
      choices: [
        (_Picture.photos, 'Choose a photo'),
        (_Picture.camera, 'Take a photo'),
        if (me.hasPicture) (_Picture.none, 'Remove picture'),
      ],
    );
    if (choice == null) return;
    final before = core.avatars[me.id];
    if (choice == .none) {
      await rust.removePicture();
    } else {
      final XFile? photo;
      try {
        photo = await ImagePicker().pickImage(
          source: choice == .camera ? .camera : .gallery,
          preferredCameraDevice: .front,
          // Makes an iPhone's photo one the server takes, and small.
          maxWidth: 1024,
          maxHeight: 1024,
          imageQuality: 90,
          requestFullMetadata: false,
        );
      } on PlatformException catch (error) {
        core.failures.add(cannotPick(error));
        return;
      }
      if (photo == null) return;
      await rust.setPicture(bytes: await photo.readAsBytes(), name: photo.name);
    }
    if (!mounted) return;
    setState(() => _sending = true);
    var failed = false;
    final failures = core.failures.stream.listen((_) {
      failed = true;
      core.look();
    });
    await core.until(
      () => failed || !identical(core.avatars[me.id], before),
      const Duration(seconds: 20),
    );
    unawaited(failures.cancel());
    if (mounted) setState(() => _sending = false);
  }

  Widget _picture(Me me) {
    final colors = ColorScheme.of(context);
    return Column(
      spacing: 4,
      children: [
        Stack(
          alignment: .center,
          children: [
            Avatar(userId: me.id, name: me.name, size: 96),
            if (_sending)
              Container(
                width: 96,
                height: 96,
                alignment: .center,
                decoration: BoxDecoration(
                  color: colors.surface.withValues(alpha: .7),
                  shape: .circle,
                ),
                child: const CircularProgressIndicator(semanticsLabel: 'Changing your picture'),
              ),
          ],
        ),
        if (me.locks.picture)
          Padding(
            padding: const .only(top: 4),
            child: DefaultTextStyle.merge(textAlign: .center, child: const Note(_managed)),
          )
        else
          TextButton(
            onPressed: _sending ? null : () => _changePicture(me),
            child: const Text('Change picture'),
          ),
      ],
    );
  }

  @override
  Widget build(BuildContext context) {
    final me = Core.of(context).me ?? widget.me;
    final locks = me.locks;
    return Scaffold(
      appBar: AppBar(
        titleSpacing: 0,
        title: const Text('Edit profile'),
        bottom: const BarLine(),
        actions: [
          if (!(locks.name && locks.nickname && locks.position))
            BarButton('Save', onPressed: _save),
        ],
      ),
      body: ListView(
        keyboardDismissBehavior: .onDrag,
        padding: const .all(16),
        children: [
          Column(
            spacing: 16,
            children: [
              _picture(me),
              for (final (label, field, locked, note) in [
                // One note says it for both names.
                ('First name', _firstName, locks.name, false),
                ('Last name', _lastName, locks.name, true),
                ('Nickname', _nickname, locks.nickname, true),
                ('Job title', _position, locks.position, true),
              ])
                LabeledField(
                  label: label,
                  controller: field,
                  words: true,
                  locked: locked,
                  note: locked && note ? _managed : null,
                  action: field == _position ? .done : .next,
                ),
            ],
          ),
        ],
      ),
    );
  }
}
