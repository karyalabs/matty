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

  /// Mentions and followed threads, newest first, and how many mentions are
  /// unread.
  List<ActivityRow> activity = const [];
  int unreadMentions = 0;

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

  void _take(CoreEvent event) {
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
      case CoreEvent_Avatar():
        avatars[event.userId] = event.bytes;
      case CoreEvent_CustomEmoji():
        customEmoji[event.name] = event.bytes;
      case CoreEvent_Image():
        _images[event.fileId] = event.bytes;
    }
    notifyListeners();
  }

  /// An attached image, or null until it has loaded. The first call asks for
  /// it.
  Uint8List? image(String fileId) {
    if (_imagesAsked.add(fileId)) rust.loadImage(fileId: fileId);
    return _images[fileId];
  }

  @override
  void dispose() {
    _events?.cancel();
    super.dispose();
  }
}

/// Hands [MattyCore] to every screen below it: `Core.of(context)`.
class const Core({super.key, required MattyCore core, required super.child})
    extends InheritedNotifier<MattyCore> {
  this : super(notifier: core);

  static MattyCore of(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<Core>()!.notifier!;
}
