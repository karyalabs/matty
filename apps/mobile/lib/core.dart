import 'dart:async';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:material_ui/material_ui.dart';
import 'package:path_provider/path_provider.dart';

import 'src/rust/api/account.dart' as rust;
import 'src/rust/api/actions.dart' as rust;
import 'src/rust/api/rows.dart';

/// What the app is showing.
enum Stage {
  /// Looking for the account that was open last.
  starting,

  /// Nobody is signed in.
  signedOut,

  /// An account, or the demo workspace.
  open,
}

/// Where the session is kept. It is not in backups of the phone.
const _keychain = FlutterSecureStorage(
  iOptions: IOSOptions(accessibility: .first_unlock_this_device),
);

/// The saved account's name in the keychain, and what stands for the demo.
const _accountKey = 'account';
const _demo = 'demo';

/// Light, dark, or as the phone is.
const _appearanceKey = 'appearance';

/// The latest of everything Rust sent. It decides nothing: rows arrive ready
/// to draw, and any screen that reads this is drawn again when they change.
class MattyCore extends ChangeNotifier {
  Stage stage = .starting;
  bool _isDemo = false;

  /// The server ended the session, so the user has to sign in again.
  bool expired = false;

  final appearance = ValueNotifier(ThemeMode.system);

  /// Whether the server can be reached, and whether everything has come from
  /// it once.
  bool online = true;
  bool loaded = false;

  Me? me;
  List<TeamTab> teams = const [];
  String teamId = '';
  List<ChannelSection> sections = const [];

  /// Direct and group messages, newest first.
  List<ChannelRow> messages = const [];

  /// Mentions and followed threads, newest first, how many mentions are
  /// unread, and how many threads are.
  List<ActivityRow> activity = const [];
  int unreadMentions = 0;
  int unreadThreads = 0;

  /// Messages begun and not sent, newest first.
  List<DraftRow> drafts = const [];

  /// Everyone to write to, once `loadPeople` has them.
  List<PersonRow> people = const [];

  /// Conversations ready to open, and what to say about what went wrong.
  final opened = StreamController<ChannelRow>.broadcast();
  final failures = StreamController<String>.broadcast();

  /// Messages of the open channels, by channel id.
  final channels = <String, List<PostRow>>{};

  /// Messages of the open threads, by the first message's id.
  final threads = <String, List<PostRow>>{};

  /// Pictures, as encoded images: by user id, by emoji name, by file id.
  final avatars = <String, Uint8List>{};
  final customEmoji = <String, Uint8List>{};
  final _images = <String, Uint8List>{};
  final _imagesAsked = <String>{};

  StreamSubscription<CoreEvent>? _events;

  /// Opens what was open last.
  Future<void> start() async {
    String? account;
    try {
      final chosen = await _keychain.read(key: _appearanceKey);
      appearance.value = .values.asNameMap()[chosen] ?? .system;
      account = await _keychain.read(key: _accountKey);
    } on PlatformException {
      // Android cannot read what it kept after some restores and updates.
    }
    if (account == _demo) return openDemo();
    // iPhone keeps the keychain when an app is deleted. Whoever installs it
    // again expects to start over.
    final (files, cache) = await _folders();
    final accounts = Directory('${files.path}/accounts');
    final left = _leftMark(files);
    if (left.existsSync()) {
      for (final folder in [accounts, Directory('${cache.path}/media')]) {
        if (folder.existsSync()) await folder.delete(recursive: true);
      }
    } else if (account != null && accounts.existsSync()) {
      return _open(account);
    }
    await _forgetSession();
    _show(.signedOut);
  }

  /// Shows the app in light or dark from now on.
  void setAppearance(ThemeMode mode) {
    appearance.value = mode;
    unawaited(_keychain.write(key: _appearanceKey, value: mode.name));
  }

  /// Opens the made-up demo workspace.
  void openDemo() {
    _isDemo = true;
    unawaited(_keychain.write(key: _accountKey, value: _demo));
    _listen(rust.openDemo());
  }

  /// Opens an account someone just signed in to. Done once there is something
  /// to show.
  Future<void> openAccount(String account) async {
    try {
      await _keychain.write(key: _accountKey, value: account);
      final left = _leftMark((await _folders()).$1);
      if (left.existsSync()) await left.delete();
    } on PlatformException {
      failures.add(
        'Your phone did not save the session. You will have to sign in again next time.',
      );
    }
    await _open(account);
    await until(() => sections.isNotEmpty || loaded, const Duration(seconds: 15));
  }

  Future<void> _open(String account) async {
    _isDemo = false;
    final (files, cache) = await _folders();
    _listen(rust.openAccount(account: account, files: files.path, cache: cache.path));
  }

  /// A file that is there from signing out until the next sign-in. While it is,
  /// no session is opened, even one the keychain would not let go of.
  static File _leftMark(Directory files) => File('${files.path}/signed-out');

  static Future<(Directory, Directory)> _folders() =>
      (getApplicationSupportDirectory(), getApplicationCacheDirectory()).wait;

  void _listen(Stream<CoreEvent> events) {
    _events?.cancel();
    _forget();
    _events = events.listen(_take);
    _show(.open);
  }

  static Future<void> _forgetSession() async {
    try {
      await _keychain.delete(key: _accountKey);
    } on PlatformException {
      // The server ended it, or the mark keeps it from being used.
    }
  }

  void _show(Stage next) {
    stage = next;
    notifyListeners();
  }

  /// Ends the session and deletes what the phone has of the account.
  Future<void> signOut() async {
    // First, so closing the app before the server answers does not undo it.
    try {
      if (!_isDemo) await _leftMark((await _folders()).$1).create();
    } on FileSystemException {
      // A full phone does not keep anyone signed in.
    }
    await _forgetSession();
    rust.signOut();
    await until(() => stage == .signedOut, const Duration(minutes: 1));
  }

  /// Drops everything about the workspace that was open.
  void _forget() {
    expired = false;
    online = true;
    loaded = false;
    me = null;
    teams = const [];
    teamId = '';
    sections = const [];
    messages = const [];
    activity = const [];
    unreadMentions = 0;
    unreadThreads = 0;
    drafts = const [];
    people = const [];
    for (final kept in [channels, threads, avatars, customEmoji, _images]) {
      kept.clear();
    }
    _imagesAsked.clear();
    _held.clear();
  }

  /// What arrived while a screen was sliding, for when it has stopped.
  final _held = <CoreEvent>[];
  int _holds = 0;

  /// Keeps every screen as it is until [release], so nothing moves or is drawn
  /// again while one slides over another.
  void hold() => _holds++;

  void release() {
    if (--_holds > 0 || _held.isEmpty) return;
    final held = [..._held];
    _held.clear();
    held.forEach(_apply);
    notifyListeners();
  }

  void _take(CoreEvent event) {
    // Signing out does not wait: the screens it closes have nothing to show.
    if (_holds > 0 && event is! CoreEvent_SignedOut) {
      _held.add(event);
      return;
    }
    _apply(event);
    notifyListeners();
  }

  void _apply(CoreEvent event) {
    switch (event) {
      case CoreEvent_SignedOut():
        _forget();
        expired = event.expired;
        stage = .signedOut;
        if (expired) unawaited(_forgetSession());
      case CoreEvent_Connection():
        online = event.online;
        loaded = event.loaded;
      case CoreEvent_Home():
        me = event.me;
        teams = event.teams;
        teamId = event.teamId;
        sections = event.sections;
        messages = event.messages;
      case CoreEvent_Channel():
        channels[event.id] = event.posts;
      case CoreEvent_Thread():
        threads[event.rootId] = event.posts;
      case CoreEvent_Activity():
        activity = event.rows;
        unreadMentions = event.mentions;
        unreadThreads = event.threads;
      case CoreEvent_Drafts():
        drafts = event.rows;
      case CoreEvent_People():
        people = event.rows;
      case CoreEvent_Opened():
        opened.add(event.channel);
      case CoreEvent_Failed():
        failures.add(event.message);
      case CoreEvent_Avatar():
        avatars[event.userId] = event.bytes;
      case CoreEvent_CustomEmoji():
        customEmoji[event.name] = event.bytes;
      case CoreEvent_Image():
        _images[event.fileId] = event.bytes;
    }
  }

  /// Waits until [ready], but no longer than [limit].
  Future<void> until(bool Function() ready, Duration limit) async {
    final done = Completer<void>();
    void check() {
      if (!done.isCompleted && ready()) done.complete();
    }

    addListener(check);
    check();
    final timer = Timer(limit, () {
      if (!done.isCompleted) done.complete();
    });
    await done.future;
    timer.cancel();
    if (!_disposed) removeListener(check);
  }

  bool _disposed = false;

  /// A channel as it stands now, or [row] when it is no longer listed.
  ChannelRow latest(ChannelRow row) => messages
      .followedBy(sections.expand((section) => section.channels))
      .firstWhere((other) => other.id == row.id, orElse: () => row);

  /// An attached image, or null until it has loaded. The first call asks for
  /// it.
  Uint8List? image(String fileId) {
    if (_imagesAsked.add(fileId)) rust.loadImage(fileId: fileId);
    return _images[fileId];
  }

  @override
  void dispose() {
    _disposed = true;
    _events?.cancel();
    opened.close();
    failures.close();
    super.dispose();
  }
}

/// Hands [MattyCore] to every screen below it: `Core.of(context)`.
class const Core({super.key, required MattyCore core, required super.child})
    extends InheritedNotifier<MattyCore> {
  this : super(notifier: core);

  static MattyCore of(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<Core>()!.notifier!;

  /// The same, for code that runs once and need not hear of changes.
  static MattyCore read(BuildContext context) =>
      context.getInheritedWidgetOfExactType<Core>()!.notifier!;
}
