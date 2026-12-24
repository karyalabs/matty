import 'dart:async';
import 'dart:typed_data';

import 'package:flutter/widgets.dart';

import 'src/rust/api/actions.dart' as rust;
import 'src/rust/api/rows.dart';

/// The latest of everything Rust sent. It decides nothing: rows arrive ready
/// to draw, and any screen that reads this is drawn again when they change.
class MattyCore extends ChangeNotifier {
  Person? me;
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

  /// Opens the made-up demo workspace.
  void openDemo() => _events = rust.openDemo().listen(_take);

  /// What arrived while a screen was sliding, for when it has stopped.
  final _held = <CoreEvent>[];
  int _holds = 0;

  /// Keeps every screen as it is until [release], so nothing moves or is drawn
  /// again while one slides over another.
  void hold() => _holds++;

  void release() {
    if (--_holds > 0 || _held.isEmpty) return;
    _held.forEach(_apply);
    _held.clear();
    notifyListeners();
  }

  void _take(CoreEvent event) {
    if (_holds > 0) {
      _held.add(event);
      return;
    }
    _apply(event);
    notifyListeners();
  }

  void _apply(CoreEvent event) {
    switch (event) {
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
