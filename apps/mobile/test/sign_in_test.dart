import 'dart:async';
import 'dart:collection';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_web_auth_2_platform_interface/flutter_web_auth_2_platform_interface.dart';
import 'package:image_picker_platform_interface/image_picker_platform_interface.dart';
import 'package:material_ui/material_ui.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:matty/about.dart';
import 'package:matty/bookmarks.dart';
import 'package:matty/commands.dart';
import 'package:matty/conversation.dart';
import 'package:matty/activity.dart';
import 'package:matty/channels.dart';
import 'package:matty/core.dart';
import 'package:matty/files.dart';
import 'package:matty/home.dart';
import 'package:matty/integrations.dart';
import 'package:matty/lists.dart';
import 'package:matty/parts.dart';
import 'package:matty/main.dart';
import 'package:matty/message.dart';
import 'package:matty/sign_in.dart';
import 'package:matty/src/rust/api/actions.dart' as rust;
import 'package:matty/src/rust/api/rows.dart';
import 'package:path_provider_platform_interface/path_provider_platform_interface.dart';
import 'package:plugin_platform_interface/plugin_platform_interface.dart';
import 'package:url_launcher_platform_interface/link.dart';
import 'package:url_launcher_platform_interface/url_launcher_platform_interface.dart';

import 'rust.dart';
import 'server.dart';

/// Signing in to a stand-in server, over the real Rust library.
/// Scrolls to [text] in the list on screen.
Future<void> _reveal(WidgetTester tester, String text) async {
  await tester.scrollUntilVisible(find.text(text), 100, scrollable: find.byType(Scrollable).last);
  await tester.pumpAndSettle();
}

void main() {
  setUpAll(loadRust);

  late Directory folder;
  late FakeServer server;
  late MattyCore core;

  /// Rust and the server answer on their own time.
  Future<void> waitFor(WidgetTester tester, bool Function() ready) async {
    // What is still loading would never settle.
    bool loading() => find.byType(CircularProgressIndicator).evaluate().isNotEmpty;
    for (var tries = 0; (!ready() || loading()) && tries < 200; tries++) {
      await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 20)));
      await tester.pump(const Duration(milliseconds: 20));
    }
    expect(ready(), isTrue);
    await tester.pumpAndSettle();
  }

  bool shows(String text) => find.text(text).evaluate().isNotEmpty;

  Future<void> start(WidgetTester tester) async {
    core = MattyCore();
    await tester.pumpWidget(Core(key: UniqueKey(), core: core, child: const MattyApp()));
    await tester.runAsync(core.start);
    await tester.pump();
  }

  Future<void> begin(WidgetTester tester) async {
    FlutterSecureStorage.setMockInitialValues({});
    await tester.runAsync(() async {
      folder = await Directory.systemTemp.createTemp('matty');
      server = await FakeServer.start();
    });
    PathProviderPlatform.instance = _Folders(folder.path);
    addTearDown(() => server.stop());
    await start(tester);
    expect(find.byType(ServerScreen), findsOneWidget);
  }

  Future<void> findServer(WidgetTester tester) async {
    await tester.enterText(find.byType(TextField), server.address);
    await tester.tap(find.text('Continue'));
    await waitFor(tester, () => find.byType(SignInScreen).evaluate().isNotEmpty);
  }

  Future<void> signIn(WidgetTester tester, String name, String password) async {
    await tester.enterText(find.byType(TextField).first, name);
    await tester.enterText(find.byType(TextField).last, password);
    await tester.tap(find.widgetWithText(FilledButton, 'Sign in'));
  }

  testWidgets('someone signs in, comes back and signs out', (tester) async {
    await begin(tester);
    await tester.enterText(find.byType(TextField), 'nowhere');
    await tester.tap(find.text('Continue'));
    await waitFor(tester, () => shows('That does not look like a server address.'));

    await findServer(tester);
    expect(find.text('Continue with GitLab'), findsOneWidget);
    await signIn(tester, 'ada', 'wrong');
    await waitFor(tester, () => shows('Wrong email, username or password.'));
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => find.byType(Shell).evaluate().isNotEmpty && shows('Town Square'));
    expect(find.byType(SignInScreen), findsNothing);

    // Closing the app and opening it again.
    core.dispose();
    await start(tester);
    await waitFor(tester, () => shows('Town Square'));

    final kept = (await const FlutterSecureStorage().read(key: 'accounts'))!;
    final key = core.accounts.current!.key;
    await tester.tap(find.text('You'));
    await tester.pumpAndSettle();
    expect(find.text('Ada Lovelace'), findsOneWidget);
    await _reveal(tester, 'Sign out');
    await tester.tap(find.text('Sign out'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Sign out').last);
    await waitFor(tester, () => find.byType(ServerScreen).evaluate().isNotEmpty);
    expect(Directory('${folder.path}/accounts').listSync(), isEmpty);
    core.dispose();
    await start(tester);
    expect(find.byType(ServerScreen), findsOneWidget);

    // The app closed before signing out was done, and the keychain kept the
    // session.
    core.dispose();
    await tester.runAsync(() async {
      await File('${folder.path}/accounts/$key.sqlite').create(recursive: true);
      await File('${folder.path}/left/$key').create(recursive: true);
    });
    FlutterSecureStorage.setMockInitialValues({'accounts': kept});
    await start(tester);
    expect(find.byType(ServerScreen), findsOneWidget);
    expect(Directory('${folder.path}/accounts').listSync(), isEmpty);
    expect(Directory('${folder.path}/left').listSync(), isEmpty);
    // It is kept until the server has ended it.
    await waitFor(tester, () => !core.accounts.isEnding);
    expect(await const FlutterSecureStorage().read(key: 'accounts'), isNot(contains('secret')));

    // Nor does a session that makes no sense.
    core.dispose();
    FlutterSecureStorage.setMockInitialValues({
      'accounts': '{"open":"x","accounts":[{"account":"{}","team":"","expired":false}]}',
    });
    await start(tester);
    await waitFor(tester, () => find.byType(ServerScreen).evaluate().isNotEmpty);

    // A backup can bring an iPhone the messages of an account without its
    // session. They go, unless they are recent or the keychain has nothing.
    Future<void> restart(String? kept) async {
      core.dispose();
      FlutterSecureStorage.setMockInitialValues({'accounts': ?kept});
      await start(tester);
      expect(find.byType(ServerScreen), findsOneWidget);
    }

    final old = File('${folder.path}/accounts/old.sqlite');
    final recent = File('${folder.path}/accounts/recent.sqlite');
    await tester.runAsync(() async {
      await old.create(recursive: true);
      await old.setLastModified(DateTime.now().subtract(const Duration(days: 8)));
      await recent.create();
    });
    await restart(null);
    await restart('not what was kept');
    await restart('{"open":null,"accounts":[{"account":"?","team":"","expired":false}]}');
    expect(old.existsSync(), isTrue);
    await restart('{"open":null,"accounts":[]}');
    expect(old.existsSync(), defaultTargetPlatform == .android);
    expect(recent.existsSync(), isTrue);

    // Signing in again is remembered again.
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square'));
    core.dispose();
    await start(tester);
    await waitFor(tester, () => shows('Town Square'));
    core.dispose();
  }, variant: const TargetPlatformVariant({.iOS, .android}));

  testWidgets('accounts outlast a keychain that cannot be read', (tester) async {
    await begin(tester);
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square'));
    core.dispose();
    final kept = await const FlutterSecureStorage().read(key: 'accounts');
    final keychain = _Keychain({'accounts': kept!})..locked = true;
    FlutterSecureStorage.setMockInitialValues(keychain);
    await start(tester);
    expect(find.byType(ServerScreen), findsOneWidget);
    await tester.tap(find.text('Try the demo'));
    await waitFor(tester, () => find.byType(Shell).evaluate().isNotEmpty);
    core.dispose();

    keychain.locked = false;
    await start(tester);
    await waitFor(tester, () => shows('Town Square') && core.accounts.all.length == 1);
    core.dispose();
  });

  testWidgets('a message is tried again, edited and deleted', (tester) async {
    await begin(tester);
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square') && core.loaded);
    await tester.tap(find.text('Town Square'));
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);

    await tester.enterText(find.byType(TextField), 'Refused');
    await tester.pump();
    await tester.tap(find.byTooltip('Send'));
    await waitFor(tester, () => shows('Try again'));
    expect(find.textContaining('Not sent. '), findsOneWidget);
    await tester.tap(find.text('Try again'));
    await waitFor(tester, () => !shows('Try again') && core.channels['town']!.last.canEdit);

    Future<void> choose(Finder message, String action) async {
      await tester.longPress(message);
      await tester.pumpAndSettle();
      await tester.ensureVisible(find.text(action));
      await tester.pumpAndSettle();
      await tester.tap(find.text(action));
      await tester.pumpAndSettle();
    }

    // Someone else's message is not the user's to change.
    await tester.longPress(find.byType(Message).last);
    await tester.pumpAndSettle();
    expect(find.text('Copy text'), findsOneWidget);
    expect(find.text('Edit message'), findsNothing);
    expect(find.text('Delete message'), findsNothing);
    await tester.tapAt(const Offset(10, 10));
    await tester.pumpAndSettle();

    // The list is drawn from the newest up.
    Finder newest() => find.byType(Message).first;
    await choose(newest(), 'Edit message');
    await tester.enterText(find.byType(TextField), 'Never mind');
    await tester.tap(find.byTooltip('Cancel'));
    await tester.pumpAndSettle();
    expect(find.widgetWithText(TextField, 'Never mind'), findsNothing);
    await choose(newest(), 'Edit message');
    expect(find.widgetWithText(TextField, 'Refused'), findsOneWidget);
    await tester.enterText(find.byType(TextField), 'Accepted');
    await tester.pump();
    await tester.tap(find.byTooltip('Save'));
    await waitFor(tester, () => shows('Edited') && find.byTooltip('Save').evaluate().isEmpty);
    expect(find.textContaining('Accepted', findRichText: true), findsOneWidget);

    // What it said before is brought back, and that is undone.
    await tester.tap(find.text('Edited'));
    await waitFor(tester, () => shows('Edit history') && shows('Restore'));
    await tester.pumpAndSettle();
    expect(find.textContaining('Current version'), findsOneWidget);
    expect(find.textContaining('Refused', findRichText: true), findsOneWidget);
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
    await tester.tap(find.text('Restore'));
    await waitFor(
      tester,
      () => server.message(core.channels['town']!.last.id) == 'Refused' && shows('Undo'),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Undo'));
    await waitFor(
      tester,
      () => find.textContaining('Accepted', findRichText: true).evaluate().isNotEmpty,
    );
    await tester.pumpAndSettle();
    await tester.longPress(newest());
    await tester.pumpAndSettle();
    await tester.tap(find.text('View edit history'));
    await waitFor(tester, () => find.text('Restore').evaluate().length == 3);
    await tester.pumpAndSettle();
    await tester.pageBack();
    await tester.pumpAndSettle();

    await choose(newest(), 'Delete message');
    await tester.tap(find.text('Delete'));
    await waitFor(tester, () => !shows('Edited'));
    expect(find.textContaining('Accepted', findRichText: true), findsNothing);
    core.dispose();
  }, variant: const TargetPlatformVariant({.iOS, .android}));

  testWidgets('a message is forwarded', (tester) async {
    await begin(tester);
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square') && core.loaded);

    Future<void> forward(String text) async {
      // What the last one said lies over the newest message.
      await tester.pump(const Duration(seconds: 5));
      await tester.pumpAndSettle();
      await tester.longPress(
        find.ancestor(
          of: find.textContaining(text, findRichText: true),
          matching: find.byType(Message),
        ),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.text('Forward'));
      await tester.pumpAndSettle();
    }

    await tester.tap(find.text('Town Square'));
    await waitFor(tester, () => shows('See you there.'));
    await forward('Lunch is at one');
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
    await tester.tap(find.text('Design').last);
    await tester.pumpAndSettle();
    expect(find.text('Forward to Design'), findsOneWidget);
    await tester.enterText(find.byType(TextField), ' Free food ');
    await tester.tap(find.widgetWithText(FilledButton, 'Forward'));
    await waitFor(tester, () => server.message(server.last).startsWith('Free food'));
    expect(server.message(server.last), 'Free food\n${server.linkTo('post1')}');
    expect(find.text('Forwarded to Design'), findsOneWidget);
    expect(find.byType(Conversation), findsOneWidget);
    expect(find.text('Forward to'), findsNothing);

    // Bea has no direct message with Ada yet, so the server makes it.
    await forward('See you there.');
    await tester.enterText(find.byType(TextField), 'bea');
    await waitFor(tester, () => shows('Bea Ortiz'));
    await tester.tap(find.text('Bea Ortiz').last);
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(FilledButton, 'Forward'));
    await waitFor(tester, () => server.message(server.last) == server.linkTo('post2'));
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);
    await tester.pageBack();
    await tester.pumpAndSettle();

    // A private channel's messages stay in it.
    await tester.tap(find.text('Hiring'));
    await waitFor(tester, () => shows('Note 200'));
    await forward('Note 200');
    expect(
      find.text('This message is from a private channel, so it can only be shared in Hiring.'),
      findsOneWidget,
    );
    await tester.tap(find.widgetWithText(FilledButton, 'Forward'));
    await waitFor(tester, () => server.message(server.last) == server.linkTo('note200'));
    core.dispose();
  });

  testWidgets('a file is attached, sent and fetched again', (tester) async {
    await begin(tester);
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square') && core.loaded);
    await tester.tap(find.text('Town Square'));
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);

    // The pickers are the phone's own, so this starts from what they answer.
    final notes = File('${folder.path}/notes.txt');
    await tester.runAsync(() => notes.writeAsString('Bring the plans.'));
    core
      ..attach('town', '', path: notes.path, name: 'notes.txt')
      ..attach('town', '', path: '${folder.path}/gone.txt', name: 'gone.txt');
    // The other one has to be up too, or its spinner never settles.
    await waitFor(
      tester,
      () =>
          find.textContaining('could not read').evaluate().isNotEmpty &&
          find.byType(CircularProgressIndicator).evaluate().isEmpty,
    );
    VoidCallback? send() => tester
        .widget<IconButton>(
          find.ancestor(of: find.byTooltip('Send'), matching: find.byType(IconButton)),
        )
        .onPressed;
    // Not without a file the user meant to send.
    expect(send(), isNull);
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
    await tester.drag(find.text('notes.txt'), const Offset(-300, 0));
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Remove gone.txt'));
    await waitFor(tester, () => send() != null);
    await tester.tap(find.byTooltip('Send'));
    await waitFor(tester, () => find.byType(AttachedFile).evaluate().isNotEmpty);
    expect(find.byType(AttachedFiles), findsNothing);
    expect(find.text('16 bytes'), findsOneWidget);

    final file = core.channels['town']!.last.files.single;
    // Tapped twice, it still opens once.
    final paths = <String?>[];
    for (var taps = 0; taps < 2; taps++) {
      unawaited(core.download(file.id, file.name).then(paths.add));
    }
    await waitFor(tester, () => paths.length == 2);
    expect(File(paths.nonNulls.single).readAsStringSync(), 'Bring the plans.');
    core.dispose();
  });

  testWidgets('files stay with a draft', (tester) async {
    await begin(tester);
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square') && core.loaded);
    Future<void> open() async {
      await tester.tap(find.text('Town Square'));
      await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);
      await tester.pump(const Duration(seconds: 1));
    }

    await open();
    final notes = File('${folder.path}/notes.txt');
    await tester.runAsync(() => notes.writeAsString('Bring the plans.'));
    await tester.enterText(find.byType(TextField), 'Here they are');
    core.attach('town', '', path: notes.path, name: 'notes.txt');
    // Left before it was up.
    await tester.pageBack();
    await waitFor(tester, () => core.draft('town', '')?.files.length == 1);

    core.dispose();
    await start(tester);
    await waitFor(tester, () => shows('Drafts') && core.loaded);
    await tester.tap(find.text('Drafts'));
    await waitFor(tester, () => shows('notes.txt'));
    expect(shows('Here they are'), isTrue);
    await tester.pumpAndSettle();
    await tester.pageBack();
    await tester.pumpAndSettle();
    await open();
    expect(shows('notes.txt'), isTrue);

    // The phone may close the app while it is out of sight.
    await tester.enterText(find.byType(TextField), 'Here they all are');
    for (final state in const <AppLifecycleState>[.inactive, .hidden, .inactive, .resumed]) {
      tester.binding.handleAppLifecycleStateChanged(state);
    }
    await waitFor(tester, () => core.draft('town', '')?.text == 'Here they all are');
    await tester.tap(find.byTooltip('Send'));
    await waitFor(tester, () => find.byType(AttachedFile).evaluate().isNotEmpty);
    await waitFor(tester, () => core.draft('town', '') == null);
    expect(find.byType(AttachedFiles), findsNothing);

    // The session ends in the middle of a message.
    await tester.enterText(find.byType(TextField), 'Not lost');
    server.ended = true;
    unawaited(rust.browseChannels());
    await waitFor(tester, () => shows('Your session ended. Sign in again to go on.'));
    server.ended = false;
    await tester.tap(find.text('Continue'));
    await waitFor(tester, () => find.byType(SignInScreen).evaluate().isNotEmpty);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square') && core.loaded);
    await waitFor(tester, () => core.draft('town', '')?.text == 'Not lost');
    core.dispose();
  });

  testWidgets('a picture is changed and removed, and other people’s follow', (tester) async {
    await begin(tester);
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square') && core.loaded);
    await tester.tap(find.text('Town Square'));
    await waitFor(tester, () => core.channels['town']?.isNotEmpty ?? false);
    expect(core.avatars, isEmpty);
    await tester.runAsync(() async => server.picture('bea', _red));
    await waitFor(tester, () => core.avatars.containsKey('bea'));
    expect(core.avatars['bea'], _red);
    await tester.pageBack();
    await tester.pumpAndSettle();

    await tester.tap(find.text('You'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Edit profile'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Change picture'));
    await tester.pumpAndSettle();
    expect(find.text('Remove picture'), findsNothing);
    final picker = ImagePickerPlatform.instance = _Photos(folder.path);
    await tester.tap(find.text('Choose a photo'));
    await waitFor(tester, () => core.avatars.containsKey('ada'));
    expect(core.avatars['ada'], _red);
    expect(picker.asked!.maxWidth, 1024);
    await waitFor(tester, () => find.byType(CircularProgressIndicator).evaluate().isEmpty);
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));

    await tester.tap(find.text('Change picture'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Remove picture'));
    await waitFor(tester, () => listEquals(core.avatars['ada'], FakeServer.generated));
    await waitFor(tester, () => !core.me!.hasPicture);
    core.dispose();
  });

  testWidgets('a status and a profile stay open until the server takes them', (tester) async {
    await begin(tester);
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square') && core.loaded);
    await tester.tap(find.text('You'));
    await tester.pumpAndSettle();

    server.refusesProfile = true;
    await tester.tap(find.text('Set a status'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('In a meeting'));
    await tester.pump();
    await tester.tap(find.text('Save'));
    await waitFor(tester, () => find.byType(SnackBar).evaluate().isNotEmpty);
    expect(find.widgetWithText(TextField, 'In a meeting'), findsOneWidget);
    server.refusesProfile = false;
    await tester.tap(find.text('Save'));
    await waitFor(tester, () => core.me!.status != null);
    await tester.pumpAndSettle();
    expect(find.text('Clear after'), findsNothing);
    expect(server.status!['duration'], 'one_hour');
    final ends = core.me!.status!.until;

    // Changing its words does not change when it ends.
    await tester.tap(find.text('In a meeting'));
    await tester.pumpAndSettle();
    expect(find.text('Today'), findsNothing);
    expect(find.textContaining('Until '), findsOneWidget);
    await tester.enterText(find.byType(TextField), 'In a long meeting');
    await tester.pump();
    await tester.tap(find.text('Save'));
    await waitFor(tester, () => core.me!.status!.text == 'In a long meeting');
    await tester.pumpAndSettle();
    expect(core.me!.status!.until, ends);
    expect(server.status!['duration'], 'date_and_time');
    // One that stays keeps staying.
    await tester.tap(find.text('In a long meeting'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Clear after'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Don’t clear'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Save'));
    await waitFor(tester, () => core.me!.status!.until == 0);
    await tester.pumpAndSettle();
    await tester.tap(find.text('In a long meeting'));
    await tester.pumpAndSettle();
    expect(find.text('Don’t clear'), findsOneWidget);
    // Nothing changed, so there is nothing to wait for.
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(find.text('Clear after'), findsNothing);

    server.refusesProfile = true;
    await tester.tap(find.text('Edit profile'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField).at(2), 'Countess');
    await tester.tap(find.text('Save'));
    await waitFor(tester, () => find.byType(SnackBar).evaluate().isNotEmpty);
    expect(find.widgetWithText(TextField, 'Countess'), findsOneWidget);
    server.refusesProfile = false;
    await tester.tap(find.text('Save'));
    await waitFor(tester, () => core.me!.profile.nickname == 'Countess');
    await tester.pumpAndSettle();
    expect(find.text('Job title'), findsNothing);
    core.dispose();
  });

  testWidgets('the password is changed and other devices are signed out', (tester) async {
    await begin(tester);
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square') && core.loaded);
    await tester.tap(find.text('You'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Security'));
    await waitFor(tester, () => shows('Mac OS · Chrome'));
    expect(find.text('iOS'), findsOneWidget);
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));

    await tester.tap(find.text('Sign out').last);
    await tester.pumpAndSettle();
    expect(find.textContaining('Mac OS · Chrome has to sign in again.'), findsOneWidget);
    await tester.tap(find.text('Sign out').last);
    await waitFor(tester, () => !shows('Mac OS · Chrome'));
    expect(server.devices.keys, ['phone']);

    await tester.tap(find.text('Change password'));
    await tester.pumpAndSettle();
    expect(find.text('At least 10 characters, with a number.'), findsOneWidget);
    Future<void> type(String current, String chosen, String again) async {
      for (final (at, text) in [current, chosen, again].indexed) {
        await tester.enterText(find.byType(TextField).at(at), text);
      }
      await tester.pump();
    }

    bool canSave() =>
        tester.widget<BarButton>(find.widgetWithText(BarButton, 'Save')).onPressed != null;
    expect(canSave(), isFalse);
    await type('wrong', 'short', 'short');
    expect(find.text('The new password doesn’t meet these rules yet.'), findsOneWidget);
    await type('wrong', 'long enough 1', 'long enough 2');
    expect(find.text('The new passwords don’t match.'), findsOneWidget);
    await type('long enough 1', 'long enough 1', 'long enough 1');
    expect(find.text('The new password is the same as the current one.'), findsOneWidget);
    expect(canSave(), isFalse);

    // The server says no, and everything typed is still there.
    await type('wrong', 'long enough 1', 'long enough 1');
    await tester.tap(find.text('Save'));
    await waitFor(tester, () => shows('That is not your current password.'));
    expect(canSave(), isTrue);
    await type('right', 'long enough 1', 'long enough 1');
    await tester.tap(find.text('Save'));
    await waitFor(tester, () => shows('Password changed.'));
    expect(find.widgetWithText(AppBar, 'Security'), findsOneWidget);
    expect(server.password, 'long enough 1');
    core.dispose();
  });

  testWidgets('what a sign-in service manages is shown but not changed', (tester) async {
    await begin(tester);
    server.directory = true;
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square') && core.loaded);
    await tester.tap(find.text('You'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Edit profile'));
    await tester.pumpAndSettle();
    // The picture, both names together, and the job title.
    expect(find.textContaining('Your sign-in service manages this.'), findsNWidgets(3));
    expect(find.text('Change picture'), findsNothing);
    TextField field(int index) => tester.widget(find.byType(TextField).at(index));
    expect([for (var i = 0; i < 4; i++) field(i).readOnly], [true, true, false, true]);
    await tester.enterText(find.byType(TextField).at(2), 'Countess');
    await tester.tap(find.text('Save'));
    await waitFor(tester, () => core.me!.profile.nickname == 'Countess');
    expect(server.patched, {'nickname': 'Countess'});

    await tester.tap(find.text('Security'));
    await waitFor(tester, () => shows('Mac OS · Chrome'));
    expect(find.textContaining('You sign in through AD/LDAP'), findsOneWidget);
    expect(find.text('Change password'), findsNothing);
    core.dispose();
  });

  testWidgets('a message is searched for, shown in its channel and saved', (tester) async {
    await begin(tester);
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square') && core.loaded);
    await tester.enterText(find.byType(TextField), 'candidate');
    await tester.pump();
    await tester.tap(find.text('Search for “candidate”'));
    await waitFor(tester, () => find.byType(ActivityTile).evaluate().isNotEmpty);
    await waitFor(tester, () => shows('Cyd Moreau in Hiring') || shows('Bea Ortiz in Hiring'));
    await tester.tap(find.byType(ActivityTile));
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);

    // In its place, with what was said before and after it.
    final message = find.textContaining('The candidate we all liked', findRichText: true);
    final list = find.byType(CustomScrollView).last;
    double place() => tester.getCenter(message).dy;
    final before = place();
    expect(before, inInclusiveRange(200, 450));
    expect(find.textContaining('Note 59', findRichText: true), findsOneWidget);
    expect(find.textContaining('Note 61', findRichText: true), findsOneWidget);
    expect(core.away, contains('hiring'));

    // What is around it stays when it is deleted.
    final next = find.textContaining('Note 61', findRichText: true);
    final below = tester.getCenter(next).dy;
    await tester.runAsync(() => rust.deleteMessage(postId: 'note60'));
    await waitFor(tester, () => message.evaluate().isEmpty);
    expect(tester.getCenter(next).dy, moreOrLessEquals(below, epsilon: .01));
    expect(find.byTooltip('Newest messages'), findsOneWidget);

    // Pages on both sides come without moving it.
    final had = core.channels['hiring']!.length;
    await tester.fling(list, const Offset(0, -6000), 6000);
    await waitFor(tester, () => core.channels['hiring']!.length > had);
    expect(message, findsNothing);
    await tester.tap(find.byTooltip('Newest messages'));
    await waitFor(tester, () => core.away.isEmpty);
    expect(find.byTooltip('Newest messages'), findsNothing);
    final newest = find.textContaining('Note 200', findRichText: true);
    expect(newest, findsOneWidget);

    await tester.longPress(newest);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Save message'));
    await tester.pumpAndSettle();
    await tester.longPress(newest);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Pin to channel'));
    await waitFor(tester, () => core.channels['hiring']!.last.pinned);
    await tester.tap(find.byTooltip('Channel details'));
    await tester.pumpAndSettle();
    expect(find.descendant(of: find.byType(ListTile), matching: find.text('1')), findsOneWidget);
    await tester.tap(find.text('Pinned messages'));
    await waitFor(tester, () => find.byType(ActivityTile).evaluate().isNotEmpty);
    expect(newest, findsOneWidget);
    await tester.pageBack();
    await tester.pumpAndSettle();
    await tester.pageBack();
    await tester.pumpAndSettle();
    await tester.pageBack();
    await tester.pumpAndSettle();
    await tester.pageBack();
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Clear'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Saved'));
    await waitFor(tester, () => find.byType(ActivityTile).evaluate().isNotEmpty);
    expect(newest, findsOneWidget);
    core.dispose();
  });

  testWidgets('files are listed for a channel, found by name and lead to their message', (
    tester,
  ) async {
    await begin(tester);
    server.say(
      'cyd',
      'design',
      'What it will cost.',
      root: 'post3',
      file: ('Launch budget.txt', utf8.encode('Not much.')),
    );
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Design') && core.loaded);
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);
    await tester.tap(find.byTooltip('Channel details'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Files'));
    await waitFor(tester, () => shows('Launch budget.txt') && shows('Launch plan.csv'));
    expect(find.textContaining('Cyd Moreau · '), findsOneWidget);
    await tester.enterText(find.byType(TextField), 'plan');
    await tester.pump();
    expect(shows('Launch budget.txt'), isFalse);
    expect(shows('Launch plan.csv'), isTrue);

    // Or by what they are and who sent them.
    await tester.tap(find.byTooltip('Clear'));
    await tester.pump();
    await tester.tap(find.text('All file types'));
    await tester.pumpAndSettle();
    expect(shows('Audio'), isFalse);
    await tester.tap(find.text('Documents'));
    await tester.pumpAndSettle();
    expect(shows('Launch budget.txt'), isTrue);
    expect(shows('Launch plan.csv'), isFalse);
    await tester.tap(find.text('From anyone'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Bea Ortiz'));
    await tester.pumpAndSettle();
    expect(shows('No files match.'), isTrue);
    await tester.tap(find.text('Documents'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('All file types'));
    await tester.pumpAndSettle();
    expect(shows('Launch plan.csv'), isTrue);
    expect(shows('Launch budget.txt'), isFalse);
    for (var back = 0; back < 3; back++) {
      await tester.pageBack();
      await tester.pumpAndSettle();
    }

    await tester.enterText(find.byType(TextField), 'launch');
    await tester.pump();
    await tester.tap(find.text('Search for “launch”'));
    await waitFor(tester, () => core.found != null);
    await tester.tap(find.text('Files'));
    await tester.pumpAndSettle();
    expect(find.textContaining('Bea Ortiz in Design · '), findsOneWidget);

    // One in a reply leads to its thread, as the channel does not show it.
    await tester.tap(find.byTooltip('More for Launch budget.txt'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Go to message'));
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);
    expect(shows('Thread'), isTrue);
    expect(find.textContaining('What it will cost.', findRichText: true), findsOneWidget);
    core.dispose();
  });

  testWidgets('a search is offered again, until it is cleared', (tester) async {
    await begin(tester);
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square') && core.loaded);
    Future<void> search(String terms) async {
      await tester.tap(find.byType(TextField));
      await tester.enterText(find.byType(TextField), terms);
      await tester.testTextInput.receiveAction(.search);
      await tester.pump();
      await tester.pump(const Duration(seconds: 1));
    }

    // Without words, it says what a search can do.
    await search('');
    expect(shows('Recent searches'), isFalse);
    await tester.tap(find.text('from:ada'));
    await tester.pump();
    expect(find.widgetWithText(TextField, 'from:'), findsOneWidget);
    await search('lunch');
    await waitFor(tester, () => find.byType(ActivityTile).evaluate().isNotEmpty);

    core.dispose();
    await start(tester);
    await waitFor(tester, () => shows('Town Square') && core.loaded);
    await search('');
    expect(shows('Recent searches'), isTrue);
    await tester.tap(find.text('lunch'));
    await waitFor(tester, () => find.byType(ActivityTile).evaluate().isNotEmpty);
    await tester.tap(find.byTooltip('Clear'));
    await tester.pumpAndSettle();
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
    await tester.tap(find.text('Clear'));
    await tester.pumpAndSettle();
    expect(shows('lunch'), isFalse);
    core.dispose();
  });

  testWidgets('older threads load at the end of the list', (tester) async {
    await begin(tester);
    server
      ..follows = 40
      ..refusesOlder = true;
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square') && core.olderThreads);
    await tester.tap(find.text('Threads'));
    await tester.pumpAndSettle();
    await tester.scrollUntilVisible(find.byType(MoreRow), 300);
    await waitFor(tester, () => shows('Couldn’t load more. Try again'));
    server.refusesOlder = false;
    await tester.tap(find.text('Couldn’t load more. Try again'));
    await waitFor(tester, () => core.activity.length == 40);
    await waitFor(tester, () => !core.olderThreads);
    await tester.scrollUntilVisible(
      find.textContaining('Thread number 39', findRichText: true),
      300,
    );
    expect(find.byType(MoreRow), findsNothing);
    core.dispose();
  });

  testWidgets('someone uses two servers', (tester) async {
    await begin(tester);
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square') && core.loaded);
    final first = server;
    final firstHost = core.me!.server;
    server = (await tester.runAsync(FakeServer.start))!..hasLab = true;
    addTearDown(first.stop);

    // The first stays open until there is a second.
    await tester.tap(find.text('You'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Server'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Add a server'));
    await tester.pumpAndSettle();
    expect(find.text('Try the demo'), findsNothing);
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => find.byType(SignInScreen).evaluate().isEmpty && core.loaded);
    final secondHost = core.me!.server;
    expect(secondHost, isNot(firstHost));
    expect(core.accounts.all, hasLength(2));
    expect(shows('Town Square'), isTrue, reason: 'it opens on Home');

    // What is unread on the first shows while the second is open.
    final firstOne = core.accounts.all.first;
    await waitFor(tester, () => core.elsewhere.containsKey(firstOne.key));
    first.say('bea', 'design', 'Did you see this, @ada?', mentions: const ['ada']);
    await waitFor(tester, () => core.mentionsOn(firstOne) > 0);
    final badge = find.descendant(of: find.byType(TeamTitle), matching: find.byType(Badge));
    expect(tester.widget<Badge>(badge).isLabelVisible, isTrue);
    await tester.tap(find.byType(TeamTitle));
    await tester.pumpAndSettle();
    expect(find.widgetWithText(MenuItemButton, firstHost), findsOneWidget);
    expect(
      find.descendant(
        of: find.widgetWithText(MenuItemButton, firstHost),
        matching: find.byType(MentionBadge),
      ),
      findsOneWidget,
    );
    await tester.tap(find.byType(TeamTitle));
    await tester.pumpAndSettle();

    // What is being written stays on the server it is for. A notification from
    // the other closes the screen and opens that one.
    final secondOne = core.accounts.all.last;
    await tester.tap(find.text('Town Square'));
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);
    await tester.pump(const Duration(seconds: 1));
    await tester.enterText(find.byType(TextField), 'Not for the other server');
    tester.state<NavigatorState>(find.byType(Navigator).first).popUntil((route) => route.isFirst);
    unawaited(core.show(firstOne));
    await waitFor(tester, () => core.me?.server == firstHost && core.loaded);
    expect(find.byType(Conversation), findsNothing);
    expect(core.drafts, isEmpty);
    unawaited(core.show(secondOne));
    await waitFor(tester, () => core.me?.server == secondHost && core.loaded);
    await waitFor(tester, () => core.draft('town', '')?.text == 'Not for the other server');

    // Of two asked for at once the last is the one that stays, also when the
    // other takes longer: it has much to delete first.
    await tester.runAsync(() async {
      final opened = Directory('${folder.path}/cache/media/${firstOne.key}/opened');
      await opened.create(recursive: true);
      for (var file = 0; file < 20000; file++) {
        File('${opened.path}/$file').createSync();
      }
    });
    var shown = 0;
    for (final one in [firstOne, secondOne]) {
      unawaited(core.show(one).then((_) => shown++));
    }
    await waitFor(tester, () => shown == 2 && core.loaded);
    expect(core.me?.server, secondHost);
    core.saveDraft('design', '', 'For the second');
    await waitFor(tester, () => core.draft('design', '')?.text == 'For the second');
    core.saveDraft('design', '', '');
    await waitFor(tester, () => core.draft('design', '') == null);
    // What a snack bar offers is for the server it came up on, also when both
    // have a message of that id.
    server.say('bea', 'design', 'Did you see this too?');
    for (final each in [first, server]) {
      each.say('ada', 'design', 'First words');
    }
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => core.channels['design']?.last.source == 'First words');
    await tester.pumpAndSettle();
    final id = core.channels['design']!.last.id;
    expect(first.message(id), 'First words');
    await tester.longPress(find.byType(Message).first);
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('Edit message'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Edit message'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), 'Second words');
    await tester.pump();
    await tester.tap(find.byTooltip('Save'));
    await waitFor(tester, () => shows('Edited') && find.byTooltip('Save').evaluate().isEmpty);
    await tester.tap(find.text('Edited'));
    await waitFor(tester, () => shows('Restore'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Restore'));
    await waitFor(tester, () => server.message(id) == 'First words' && shows('Undo'));
    await tester.pumpAndSettle();
    final undo = tester.widget<SnackBarAction>(find.byType(SnackBarAction)).onPressed;
    tester.state<NavigatorState>(find.byType(Navigator).first).popUntil((route) => route.isFirst);
    unawaited(core.show(firstOne));
    await waitFor(tester, () => core.me?.server == firstHost && core.loaded);
    await tester.pump(const Duration(milliseconds: 500));
    expect(find.text('Undo'), findsNothing);
    undo();
    // Long enough for it to arrive if it was sent.
    await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 300)));
    expect(first.message(id), 'First words');
    expect(server.message(id), 'First words');
    unawaited(core.show(secondOne));
    await waitFor(tester, () => core.me?.server == secondHost && core.loaded);

    // Each keeps the team that was open.
    core.showTeam('lab');
    await waitFor(tester, () => shows('Bench'));
    await tester.tap(find.byType(TeamTitle));
    await tester.pumpAndSettle();
    await tester.tap(find.text(firstHost));
    await waitFor(tester, () => core.me?.server == firstHost && shows('Town Square'));
    await tester.tap(find.byType(TeamTitle));
    await tester.pumpAndSettle();
    await tester.tap(find.text(secondHost));
    await waitFor(tester, () => core.me?.server == secondHost && shows('Bench'));

    // A link to the other opens there.
    core.showTeam('team');
    await waitFor(tester, () => shows('Design'));
    server.say('bea', 'design', 'It is [over there](${first.address}/example/channels/hiring).');
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => find.textContaining('over there').evaluate().isNotEmpty);
    await tester.tapOnText(find.textRange.ofSubstring('over there'));
    await waitFor(tester, () => core.me?.server == firstHost && shows('Message Hiring'));
    await tester.pageBack();
    await tester.pumpAndSettle();
    unawaited(core.show(secondOne));
    await waitFor(tester, () => core.me?.server == secondHost && core.loaded);
    core.showTeam('lab');
    await waitFor(tester, () => shows('Bench'));

    // The one shown opens again.
    core.dispose();
    await start(tester);
    await waitFor(tester, () => shows('Bench'));

    // A session that ends does not shut the user out of the other server.
    core.dispose();
    server.ended = true;
    await start(tester);
    await waitFor(tester, () => shows('Your session ended. Sign in again to go on.'));
    expect(find.widgetWithText(TextField, server.address), findsOneWidget);
    await tester.tap(find.text('Go to $firstHost'));
    await waitFor(tester, () => core.me?.server == firstHost && shows('Town Square'));

    // Nor does a link to that one: it opens after signing in again.
    first.say('bea', 'design', 'Or [the other](${server.linkTo('note60')}).');
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => find.textContaining('the other').evaluate().isNotEmpty);
    await tester.tapOnText(find.textRange.ofSubstring('the other'));
    await tester.pumpAndSettle();
    expect(find.byType(ServerScreen), findsOneWidget);
    await tester.pageBack();
    await tester.pumpAndSettle();
    expect(find.byType(Conversation), findsOneWidget);
    await tester.pageBack();
    await tester.pumpAndSettle();
    await tester.tap(find.text('You'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Server'));
    await tester.pumpAndSettle();
    expect(find.text('Sign in again'), findsOneWidget);
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
    await expectLater(tester, meetsGuideline(labeledTapTargetGuideline));
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
    tester.platformDispatcher.clearTextScaleFactorTestValue();
    await tester.pumpAndSettle();
    final files = Directory('${folder.path}/accounts');
    final second = core.accounts.all.last.key;
    expect(files.listSync().where((file) => file.path.contains(second)), isNotEmpty);
    await tester.tap(find.byTooltip('Sign out of $secondHost'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Sign out'));
    await waitFor(tester, () => !shows(secondHost));
    await waitFor(
      tester,
      () => files.listSync().where((file) => file.path.contains(second)).isEmpty,
    );

    // Signing out of the one shown opens the next.
    server.ended = false;
    await tester.tap(find.text('Add a server'));
    await tester.pumpAndSettle();
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => core.me?.server == secondHost && core.loaded);
    await tester.tap(find.text('You'));
    await tester.pumpAndSettle();
    await _reveal(tester, 'Sign out');
    await tester.tap(find.text('Sign out'));
    await tester.pumpAndSettle();
    final leaving = core.accounts.current!.key;
    await tester.tap(find.text('Sign out').last);
    await waitFor(tester, () => core.me?.server == firstHost && shows('Town Square'));
    expect(core.accounts.all, hasLength(1));
    expect(files.listSync().where((file) => file.path.contains(leaving)), isEmpty);
    core.dispose();
  });

  testWidgets('own words and groups are mentions', (tester) async {
    await begin(tester);
    server
      ..settings = {'mention_keys': 'ada,@ada,deploy', 'first_name': 'false', 'channel': 'true'}
      ..groups = ['developers', 'sales']
      ..say('bea', 'design', 'Can we Deploy today?')
      ..say('cyd', 'design', 'Lunch for @developers is here.')
      ..say('cyd', 'design', 'Numbers for @sales are in.');
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Design') && core.loaded);
    await tester.tap(find.text('Activity'));
    await waitFor(tester, () => find.byType(ActivityTile).evaluate().length == 2);
    expect(find.textContaining('Can we', findRichText: true), findsOneWidget);
    expect(find.textContaining('Lunch for', findRichText: true), findsOneWidget);

    bool marked(String text) => core.activity
        .expand((row) => row.spans)
        .any((span) => span.text == text && span.mentionsMe);
    expect(marked('Deploy'), isTrue);
    expect(marked('@developers'), isTrue);
    core.dispose();
  });

  testWidgets('pictures written into a message', (tester) async {
    final opened = <String>[];
    UrlLauncherPlatform.instance = _Launcher(opened.add);
    await begin(tester);
    const page = 'https://example.com/builds';
    final [plan, badge] = [
      for (final name in ['plan', 'badge']) '${server.address}/$name.png',
    ];
    server.say(
      'bea',
      'design',
      'The room: ![Floor plan]($plan) It is bright. [![Build]($badge =60x40)]($page)',
      images: {
        plan: {'width': 400, 'height': 200},
        badge: {'width': 120, 'height': 80},
      },
    );
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Design') && core.loaded);
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => find.byType(AttachedImage).evaluate().length == 2);
    expect(find.textContaining('It is bright.', findRichText: true), findsOneWidget);
    expect(find.textContaining('![', findRichText: true), findsNothing);

    // One is a link, and the other opens large.
    await tester.tap(find.byType(AttachedImage).last);
    await waitFor(tester, () => opened.isNotEmpty);
    expect(opened, [page]);
    expect(find.byType(ImageScreen), findsNothing);
    // One that names another site asks first, like a link in words.
    server.say(
      'bea',
      'design',
      '[![github.com/acme]($badge =60x40)](https://elsewhere.example/login)',
      images: {
        badge: {'width': 120, 'height': 80},
      },
    );
    final disguised = find.byWidgetPredicate(
      (widget) => widget is AttachedImage && widget.image.name == 'github.com/acme',
    );
    await waitFor(tester, () => disguised.evaluate().isNotEmpty);
    await tester.tap(disguised);
    await tester.pumpAndSettle();
    expect(find.textContaining('reads github.com but goes to elsewhere.example'), findsOneWidget);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(opened, [page]);
    // It is not on the server, so its name takes its place.
    await waitFor(tester, () => shows('Floor plan'));
    await tester.tap(find.text('Floor plan'));
    await tester.pumpAndSettle();
    expect(find.byType(ImageScreen), findsOneWidget);
    await tester.tap(find.text('Could not load it. Try again'));
    await tester.pump();
    expect(shows('Could not load it. Try again'), isFalse);
    await waitFor(tester, () => shows('Could not load it. Try again'));
    core.dispose();
  });

  testWidgets('an integration has buttons, menus and forms', (tester) async {
    await begin(tester);
    server.offerDeploy();
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Design') && core.loaded);
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => shows('Approve'));

    // What it answers is for the user alone, until they dismiss it.
    await tester.tap(find.text('Approve'));
    await tester.pump();
    expect(core.acting, hasLength(1));
    await waitFor(tester, () => shows('Only visible to you') && core.acting.isEmpty);
    expect(server.pressed, ['approve']);
    await tester.longPress(find.textContaining('You approved 1842.', findRichText: true));
    await tester.pumpAndSettle();
    expect(find.text('Copy text'), findsOneWidget);
    expect(find.text('Reply in thread'), findsNothing);
    expect(find.text('Delete message'), findsNothing);
    await tester.tap(find.text('Dismiss').last);
    await tester.pumpAndSettle();
    expect(find.text('Only visible to you'), findsNothing);

    // A refusal says so, and the button can be pressed again.
    await tester.tap(find.text('Reject'));
    await waitFor(tester, () => find.textContaining('asleep').evaluate().isNotEmpty);
    expect(core.acting, isEmpty);
    ScaffoldMessenger.of(tester.element(find.text('Where'))).removeCurrentSnackBar();
    await tester.pumpAndSettle();

    // A short menu is a sheet, and people have a screen with a search box.
    await tester.tap(find.text('Where'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Production'));
    await waitFor(tester, () => server.pressed.last == 'where production' && core.acting.isEmpty);
    expect(shows('Production'), isTrue);
    await tester.tap(find.text('Assign to'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), 'cyd');
    await tester.pumpAndSettle();
    await tester.tap(find.byType(ListTile).first);
    await waitFor(tester, () => server.pressed.last == 'assign cyd' && core.acting.isEmpty);

    // A form for another device of the user stays away.
    server.openForm('elsewhere');
    await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 300)));
    await tester.pumpAndSettle();
    expect(find.byType(FormScreen), findsNothing);

    await tester.tap(find.text('Plan'));
    await waitFor(tester, () => find.byType(FormScreen).evaluate().isNotEmpty);
    expect(find.text('Plan the release'), findsOneWidget);
    expect(find.text('Mon, Jan 11, 2027'), findsOneWidget);
    Future<void> tap(Finder what) async {
      // A box that was just typed in scrolls into view first.
      await tester.pumpAndSettle();
      await tester.ensureVisible(what);
      await tester.pumpAndSettle();
      await tester.tap(what);
    }

    // What the phone can tell is not sent.
    await tester.enterText(find.byType(TextField).at(0), 'no');
    await tester.enterText(find.byType(TextField).at(1), '7');
    await tap(find.text('Next'));
    await tester.pumpAndSettle();
    expect(find.text('Must be at least 3 characters.'), findsOneWidget);
    expect(find.text('This field is required.'), findsOneWidget);
    expect(server.sent, isEmpty);

    // The integration finds what the user looks for.
    await tap(find.text('Pick a cluster'));
    await waitFor(tester, () => shows('Oslo') && shows('Mumbai'));
    await tester.enterText(find.byType(TextField).last, 'mum');
    await waitFor(tester, () => shows('Mumbai') && !shows('Oslo'));
    await tester.tap(find.text('Mumbai'));
    await tester.pumpAndSettle();
    await tap(find.text('Choose'));
    await tester.pumpAndSettle();
    final people = find.descendant(of: find.byType(ChoiceScreen), matching: find.byType(ListTile));
    await tester.tap(people.at(0));
    await tester.tap(people.at(1));
    await tester.tap(find.text('Done'));
    await tester.pumpAndSettle();

    // It refuses a name, and then has another step.
    await tester.enterText(find.byType(TextField).at(0), 'taken');
    await tap(find.text('Next'));
    await waitFor(tester, () => shows('Another release has this name.'));
    expect(find.text('That did not work.'), findsOneWidget);
    await tester.enterText(find.byType(TextField).at(0), 'Winter');
    await tap(find.text('Next'));
    await waitFor(tester, () => shows('Plan the rollout'));
    final first = server.sent.last['submission']! as Map<String, Object?>;
    expect(first, {
      'name': 'Winter',
      'tickets': 7,
      'notes': null,
      'cluster': 'mumbai',
      'reviewers': hasLength(2),
      'day': '2027-01-11',
      'start': '2027-01-11T09:30:00Z',
    });
    expect(server.sent.last['channel_id'], 'design');
    expect(server.sent.last['team_id'], 'team');

    // A choice changes the form.
    await tester.tap(find.text('Everyone at once'));
    await waitFor(tester, () => shows('I am sure'));
    final changed = server.sent.last['submission']! as Map<String, Object?>;
    expect(changed['selected_field'], 'rollout');
    await tester.tap(find.text('Plan it'));
    await tester.pumpAndSettle();
    expect(find.text('This field is required.'), findsOneWidget);
    await tester.tap(find.text('I am sure'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Plan it'));
    await waitFor(tester, () => find.byType(FormScreen).evaluate().isEmpty);
    final last = server.sent.last['submission']! as Map<String, Object?>;
    expect((last['name'], last['rollout'], last['sure']), ('Winter', 'all', true));

    // Closing it is told to the integration that asked for that.
    await tap(find.text('Plan'));
    await waitFor(tester, () => find.byType(FormScreen).evaluate().isNotEmpty);
    await tester.tap(find.byType(CloseButton));
    await waitFor(tester, () => server.sent.last['cancelled'] == true);
    expect(find.byType(FormScreen), findsNothing);
    core.dispose();
  });

  testWidgets('an integration\'s card and form fit large text', (tester) async {
    await begin(tester);
    server.offerDeploy();
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Design') && core.loaded);
    tester.view.physicalSize = const Size(320, 568);
    tester.view.devicePixelRatio = 1;
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearAllTestValues);
    await tester.pumpAndSettle();
    await _reveal(tester, 'Design');
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => shows('Plan'));
    await tester.ensureVisible(find.text('Plan'));
    await tester.pumpAndSettle();
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
    await tester.tap(find.text('Plan'));
    await waitFor(tester, () => find.byType(FormScreen).evaluate().isNotEmpty);
    for (final label in ['Notes (optional)', 'Day', 'Start (optional)', 'Next']) {
      await _reveal(tester, label);
      await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
      await expectLater(tester, meetsGuideline(labeledTapTargetGuideline));
      expect(tester.takeException(), isNull);
    }
    core.dispose();
  });

  testWidgets('slash commands are listed, run and refused', (tester) async {
    await begin(tester);
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Design') && core.loaded);
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);
    final box = find.descendant(of: find.byType(Composer), matching: find.byType(TextField));
    String written() => tester.widget<TextField>(box).controller!.text;
    Finder row(String line) => find.descendant(
      of: find.byType(CommandList),
      matching: find.textContaining(line, findRichText: true),
    );
    bool lists(String line) => row(line).evaluate().isNotEmpty;
    Future<void> send(String line) async {
      await tester.enterText(box, line);
      await tester.pump();
      await tester.tap(find.byTooltip('Send'));
    }

    // Mattermost's own are there at once, and nothing moves as others join.
    await tester.tap(box);
    await tester.enterText(box, '/');
    await tester.pump();
    final first = tester.getRect(row('/away'));
    await waitFor(
      tester,
      () => tester.widget<CommandList>(find.byType(CommandList)).rows.length > 23,
    );
    expect(tester.getRect(row('/away')), first);
    await tester.enterText(box, '/sh');
    await waitFor(tester, () => lists('Shrug in the server’s words'));
    expect(lists('/shortcuts'), isFalse);
    await tester.enterText(box, 'no/sh');
    await tester.pump();
    expect(find.byType(CommandList).hitTestable(), findsNothing);

    // Past the name, what the server says may follow.
    await tester.enterText(box, '/dep');
    await waitFor(tester, () => lists('/deploy'));
    await tester.tap(row('/deploy'));
    await waitFor(tester, () => lists('/deploy staging'));
    expect(written(), '/deploy ');
    await tester.tap(row('/deploy staging'));
    await tester.pumpAndSettle();
    expect(written(), '/deploy staging ');

    // It stays until the server has taken it, and is no message.
    final taken = Completer<void>();
    server.running = taken.future;
    await tester.enterText(box, '/deploy staging 1842');
    await tester.pump();
    await tester.tap(find.byTooltip('Send'));
    await tester.pump();
    expect(written(), '/deploy staging 1842');
    expect(find.bySemanticsLabel('Sending'), findsOneWidget);
    taken.complete();
    await waitFor(tester, () => written().isEmpty);
    await waitFor(tester, () => shows('Only visible to you'));
    expect(find.textContaining('Deploying staging 1842.', findRichText: true), findsOneWidget);
    expect(server.commands.single, {
      'command': '/deploy staging 1842',
      'channel_id': 'design',
      'team_id': 'team',
    });
    await send('/app');
    await waitFor(
      tester,
      () => find.textContaining('The app says hello.', findRichText: true).evaluate().isNotEmpty,
    );

    // A refusal keeps the line, and goes when that changes.
    const refusal = "Command with a trigger of 'nope' not found.";
    await send('/nope');
    await waitFor(tester, () => shows(refusal));
    expect(written(), '/nope');
    await tester.enterText(box, '/nop');
    await tester.pump();
    expect(shows(refusal), isFalse);

    // The form it opens is for this channel.
    await send('/plan');
    await waitFor(tester, () => find.byType(FormScreen).evaluate().isNotEmpty);
    await tester.tap(find.byType(CloseButton));
    await waitFor(tester, () => server.sent.isNotEmpty);
    expect((server.sent.last['channel_id'], server.sent.last['team_id']), ('design', 'team'));

    // What the app does itself.
    await send('/code let x = 1;');
    await waitFor(
      tester,
      () => find.textContaining('let x', findRichText: true).evaluate().isNotEmpty,
    );
    await send('/mute');
    await waitFor(tester, () => server.notify('design')['mark_unread'] == 'mention');
    expect(shows('Channel muted.'), isTrue);
    ScaffoldMessenger.of(tester.element(box)).removeCurrentSnackBar();
    await tester.pumpAndSettle();
    await send('/collapse');
    await waitFor(
      tester,
      () => server.preferences[('display_settings', 'collapse_previews')] == 'true',
    );
    ScaffoldMessenger.of(tester.element(box)).removeCurrentSnackBar();
    await tester.pumpAndSettle();
    await send('/header');
    await tester.pumpAndSettle();
    expect(find.text('Edit channel'), findsOneWidget);
    await tester.tap(find.byType(BackButton));
    await tester.pumpAndSettle();
    expect(written(), isEmpty);
    await send('/search icons');
    await waitFor(tester, () => find.text('Search').evaluate().isNotEmpty && core.found != null);
    await tester.tap(find.byType(BackButton));
    await tester.pumpAndSettle();
    await send('/leave');
    await tester.pumpAndSettle();
    expect(find.text('Leave Design?'), findsOneWidget);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    final ran = server.commands.length;

    // A place to go opens like a link.
    await send('/join town');
    await waitFor(tester, () => find.text('Message Town Square').evaluate().isNotEmpty);
    expect(server.commands, hasLength(ran + 1));
    await send('/settings');
    await tester.pumpAndSettle();
    expect(find.text('Edit profile'), findsOneWidget);
    expect(find.byType(Conversation), findsNothing);
    core.dispose();
  });

  testWidgets('a slash command of a thread runs there, and large text fits', (tester) async {
    await begin(tester);
    server.say('cyd', 'town', 'In here.', root: 'post0');
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square') && core.loaded);
    await tester.tap(find.text('Town Square'));
    await waitFor(tester, () => shows('1 reply'));
    await tester.tap(find.text('1 reply'));
    await waitFor(tester, () => shows('Thread'));
    final box = find.byType(TextField).last;
    await tester.enterText(box, '/deploy staging');
    await tester.pump();
    await tester.tap(find.byTooltip('Send').last);
    await waitFor(tester, () => shows('Only visible to you'));
    expect(server.commands.single['root_id'], 'post0');
    await tester.tap(find.text('Dismiss').last);
    await tester.pumpAndSettle();

    tester.view.physicalSize = const Size(320, 568);
    tester.view.devicePixelRatio = 1;
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearAllTestValues);
    await tester.pumpAndSettle();
    await tester.tap(box);
    await tester.enterText(box, '/d');
    await waitFor(
      tester,
      () => find.textContaining('/deploy', findRichText: true).evaluate().isNotEmpty,
    );
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
    await expectLater(tester, meetsGuideline(labeledTapTargetGuideline));
    expect(tester.takeException(), isNull);
    await tester.enterText(box, '/a-command-that-nobody-made');
    await tester.pump();
    await tester.tap(find.byTooltip('Send').last);
    await waitFor(tester, () => find.textContaining('not found.').evaluate().isNotEmpty);
    expect(tester.takeException(), isNull);
    core.dispose();
  });

  testWidgets('notifications come here, lead to their message and stop', (tester) async {
    debugDefaultTargetPlatformOverride = .iOS;
    final phone = _Phone(tester);
    await begin(tester);
    server.notifies = true;
    server.notify('hiring')['mark_unread'] = 'mention';
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => server.phone != null && core.loaded);
    final key = core.accounts.open!;
    expect(server.phone, {'token': 'c0ffee', 'sandbox': true, 'account': key});
    expect(phone.asked('badge'), {'count': core.waiting});

    // The icon counts a mention, and not @all in a muted channel.
    final before = core.waiting;
    server
      ..say('bea', 'hiring', 'Hello @all', mentions: const ['ada'])
      ..say('bea', 'design', 'Look, @ada', mentions: const ['ada']);
    await waitFor(
      tester,
      () => core.sections.any(
        (section) => section.channels.any((row) => row.id == 'design' && row.mentions > 0),
      ),
    );
    expect(phone.asked('badge'), {'count': before + 1});

    // Tapped while another conversation is open.
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);
    expect(phone.asked('showing'), {'account': key, 'channel': 'design', 'root': ''});
    await phone.tap({'account': key, 'channel': 'hiring', 'root': '', 'post': 'note60'});
    final message = find.textContaining('The candidate we all liked', findRichText: true);
    await waitFor(tester, () => message.hitTestable().evaluate().isNotEmpty);
    expect(phone.asked('showing'), {'account': key, 'channel': 'hiring', 'root': ''});
    expect(find.byType(Conversation), findsOneWidget);

    // Signing out where the server does not hear it.
    server.keepsSessions = true;
    unawaited(core.signOut());
    await waitFor(tester, () => find.byType(ServerScreen).evaluate().isNotEmpty);
    expect(phone.asked('accounts'), {'keys': <String>[]});
    expect(phone.asked('badge'), {'count': 0});
    expect(phone.calls.map((call) => call.method), contains('unregister'));
    await waitFor(tester, () => core.accounts.isEnding);
    server.keepsSessions = false;
    unawaited(core.endSessions());
    await waitFor(tester, () => !core.accounts.isEnding);
    expect(server.signOuts, isPositive);
    core.dispose();
    debugDefaultTargetPlatformOverride = null;
  });

  testWidgets('signing in again ends the session before', (tester) async {
    await begin(tester);
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Design') && core.loaded);
    final before = core.accounts.current!.account;
    final again = before.replaceFirst('secret', 'secret2');
    expect(again, isNot(before));
    await tester.runAsync(() async {
      await core.accounts.add(again);
      expect(core.accounts.isEnding, isTrue);
      await core.endSessions();
    });
    expect(server.signOuts, 1);
    expect(core.accounts.isEnding, isFalse);
    expect(core.accounts.all, hasLength(1));

    // An iPhone keeps the session of an app that is deleted. Installed again,
    // it starts over and ends that one.
    await tester.runAsync(() async {
      await core.accounts.add(before);
      await core.accounts.save();
    });
    core.dispose();
    await tester.runAsync(() => Directory('${folder.path}/accounts').delete(recursive: true));
    await start(tester);
    expect(find.byType(ServerScreen), findsOneWidget);
    await waitFor(tester, () => !core.accounts.isEnding);
    expect(server.signOuts, 2);
    core.dispose();
  });

  testWidgets('someone who left before allowing notifications gets none', (tester) async {
    debugDefaultTargetPlatformOverride = .iOS;
    final phone = _Phone(tester)..allowed = Completer();
    await begin(tester);
    server.notifies = true;
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(
      tester,
      () => phone.calls.any((call) => call.method == 'register') && shows('Design'),
    );
    unawaited(core.signOut());
    await waitFor(tester, () => find.byType(ServerScreen).evaluate().isNotEmpty);
    phone.allowed!.complete();
    await waitFor(tester, () => server.signOuts > 0 && !core.accounts.isEnding);
    expect(server.phone, isNull);
    core.dispose();
    debugDefaultTargetPlatformOverride = null;
  });

  testWidgets('nobody is asked about notifications that cannot come', (tester) async {
    debugDefaultTargetPlatformOverride = .iOS;
    final phone = _Phone(tester);
    await begin(tester);
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Design') && core.loaded);
    bool asked() => phone.calls.any((call) => call.method == 'register');
    expect(asked(), isFalse);

    // An admin adds the plugin, which then tries its key with Apple first.
    void comeBack() {
      for (final state in const <AppLifecycleState>[.inactive, .hidden, .inactive, .resumed]) {
        tester.binding.handleAppLifecycleStateChanged(state);
      }
    }

    server
      ..notifies = true
      ..canNotify = false;
    comeBack();
    await waitFor(tester, () => server.askedToNotify == 1);
    expect(asked(), isFalse);
    server.canNotify = true;
    // The first time it may still be hearing that the server cannot.
    for (var tries = 0; server.phone == null && tries < 40; tries++) {
      comeBack();
      await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 100)));
      await tester.pump();
    }
    expect(asked(), isTrue);
    core.dispose();
    debugDefaultTargetPlatformOverride = null;
  });

  testWidgets('what arrives in the conversation on screen is read', (tester) async {
    await begin(tester);
    server.say('cyd', 'design', 'What do we need?');
    final root = server.last;
    server.say('bea', 'design', 'A list', root: root);
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Design') && core.loaded);
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => server.read.isNotEmpty && shows('Message Design'));
    ChannelRow design() =>
        core.sections.expand((section) => section.channels).firstWhere((row) => row.id == 'design');
    int views() => server.read.where((id) => id == 'design').length;
    Future<void> say(String text) async {
      server.say('bea', 'design', text);
      await waitFor(tester, () => find.text(text, findRichText: true).evaluate().isNotEmpty);
    }

    /// Time for a request that should not come.
    Future<void> wait() async {
      await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 300)));
      await tester.pumpAndSettle();
    }

    final before = views();
    await say('Still there?');
    await waitFor(tester, () => views() > before && !design().unread);

    // One Ada does not follow is not read. One she does is, also when the list
    // of threads does not have it.
    await tester.tap(find.textContaining('1 reply'));
    await waitFor(tester, () => shows('Thread'));
    await wait();
    expect(server.read, isNot(contains(root)));
    await tester.pageBack();
    await tester.pumpAndSettle();
    server.followed = root;
    await tester.tap(find.textContaining('1 reply'));
    await waitFor(tester, () => server.read.contains(root));
    expect(core.unreadThreads, 0);
    server.read.remove(root);

    // Nor is the channel under it, while new replies are.
    final covered = views();
    server.say('bea', 'design', 'And a budget', root: root);
    server.follow(root, unread: 1);
    await waitFor(
      tester,
      () => server.read.contains(root) && core.activity.any((row) => row.rootId == root),
    );
    await waitFor(tester, () => core.unreadThreads == 0);
    server.say('bea', 'design', 'Below the thread');
    await wait();
    expect((views(), design().unread), (covered, true));
    await tester.pageBack();
    await waitFor(tester, () => views() > covered && !design().unread);

    // What another device marks unread stays so until there is more to read. A
    // reply in a thread is not here.
    final elsewhere = views();
    server.markUnread('design');
    await waitFor(tester, () => design().unread);
    server.say('bea', 'design', 'And another', root: root);
    await wait();
    expect((views(), design().unread), (elsewhere, true));
    await say('Something new');
    await waitFor(tester, () => views() > elsewhere && !design().unread);

    // What the user marks unread stays so while they are there.
    final marked = views();
    await tester.runAsync(() => rust.markUnread(postId: root));
    await say('One more');
    await wait();
    expect((views(), design().unread), (marked, true));
    await tester.pageBack();
    await tester.pumpAndSettle();
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => shows('Message Design') && !design().unread);

    // Nor is anything while the app is hidden, but once it is back.
    void to(List<AppLifecycleState> states) =>
        states.forEach(tester.binding.handleAppLifecycleStateChanged);
    to([.inactive, .hidden, .paused]);
    final hidden = views();
    server.say('bea', 'design', 'Hello?');
    await wait();
    expect((views(), design().unread), (hidden, true));
    to([.hidden, .inactive, .resumed]);
    await waitFor(tester, () => views() > hidden && !design().unread);
    core.dispose();
  });

  testWidgets('a long thread loads as it is read', (tester) async {
    await begin(tester);
    final start = DateTime.now().subtract(const Duration(hours: 4));
    server.say('bea', 'design', 'What do we need?', at: start);
    final root = server.last;
    for (var n = 1; n <= 120; n++) {
      server.say(
        'cyd',
        'design',
        'Item $n',
        root: root,
        at: start.add(Duration(minutes: n)),
      );
    }
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Design') && core.loaded);
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => find.textContaining('120 replies').evaluate().isNotEmpty);
    await tester.tap(find.textContaining('120 replies'));
    await waitFor(tester, () => shows('Thread') && core.olderReplies.containsKey(root));
    expect(core.threads[root], hasLength(51));

    Future<void> up(bool Function() done) async {
      for (var tries = 0; tries < 60 && !done(); tries++) {
        await tester.drag(find.byType(Scrollable).first, const Offset(0, 500));
        await tester.pump(const Duration(milliseconds: 50));
        await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 20)));
      }
      expect(done(), isTrue);
    }

    server.refusesReplies = true;
    await up(() => shows('Couldn’t load more. Try again'));
    expect(shows('120 replies'), isTrue, reason: 'not only those that are here');
    server.refusesReplies = false;
    await tester.tap(find.text('Couldn’t load more. Try again'));
    await up(() => shows('Item 1') && shows('What do we need?'));
    expect(core.threads[root], hasLength(121));
    expect(find.byType(MoreRow), findsNothing);
    core.dispose();
  });

  testWidgets('without collapsed threads a reply in the channel opens its thread', (tester) async {
    await begin(tester);
    server
      ..threadsHere = 'disabled'
      ..say('bea', 'design', 'What do we need?');
    final root = server.last;
    server.say('cyd', 'design', 'Paint', root: root);
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Design') && core.loaded);
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => shows('Paint'));
    await tester.longPress(find.text('Paint'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Reply in thread'));
    await waitFor(tester, () => shows('Thread') && shows('What do we need?'));
    expect(core.threads[root], hasLength(2));
    core.dispose();
  });

  testWidgets('a thread says that it could not be loaded', (tester) async {
    await begin(tester);
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Design') && core.loaded);
    final design = core.sections
        .expand((section) => section.channels)
        .firstWhere((channel) => channel.id == 'design');
    server.refusesReplies = true;
    Future<void> open() =>
        openConversation(tester.element(find.byType(Shell)), design, rootId: 'post3');
    unawaited(open());
    await waitFor(tester, () => shows('This could not be loaded. Go back and try again.'));
    await tester.pageBack();
    await tester.pumpAndSettle();
    server.refusesReplies = false;
    unawaited(open());
    await waitFor(tester, () => find.byType(Message).evaluate().isNotEmpty);
    core.dispose();
  });

  testWidgets('older messages load after a page of them failed', (tester) async {
    await begin(tester);
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Hiring') && core.loaded);
    await tester.tap(find.text('Hiring'));
    await waitFor(tester, () => find.byType(Message).evaluate().isNotEmpty);
    var failed = 0;
    final failures = core.notShown.stream.listen((_) => failed++);
    Future<void> up(bool Function() done) async {
      for (var tries = 0; tries < 60 && !done(); tries++) {
        await tester.drag(find.byType(Scrollable).first, const Offset(0, 500));
        await tester.pump(const Duration(milliseconds: 50));
        await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 20)));
        await tester.pump();
      }
      expect(done(), isTrue);
    }

    server.refusesPages = true;
    final had = core.channels['hiring']!.length;
    await up(() => failed > 0);
    // It waits to be scrolled again.
    await tester.pump();
    await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 200)));
    await tester.pump();
    expect(failed, 1);
    server.refusesPages = false;
    await up(() => core.channels['hiring']!.length > had);
    unawaited(failures.cancel());
    core.dispose();
  });

  testWidgets('what is read stays as it is when messages come', (tester) async {
    await begin(tester);
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Hiring') && core.loaded);
    await tester.tap(find.text('Hiring'));
    await waitFor(tester, () => find.byType(Message).evaluate().isNotEmpty);
    Finder message(String text) => find.textContaining(text, findRichText: true);
    Future<void> say(String text) async {
      final had = core.channels['hiring']!.last.id;
      server.say('bea', 'hiring', text);
      await waitFor(tester, () => core.channels['hiring']!.last.id != had);
    }

    await say('```\n${'wide ' * 40}\n```');
    ScrollPosition code() =>
        Scrollable.of(tester.element(find.textContaining('wide wide'))).position;
    code().jumpTo(120);
    await say('One more');
    expect(message('One more'), findsOneWidget);
    expect(code().pixels, 120, reason: 'a code block stays where it was scrolled to');

    await tester.drag(find.byType(Scrollable).first, const Offset(0, 700));
    await tester.pumpAndSettle();
    final reading = message('Note 190');
    final place = tester.getTopLeft(reading);
    await say('Said ${'while they read further up ' * 9}');
    await say('And this');
    expect(tester.getTopLeft(reading), place);
    expect(find.byTooltip('Newest messages'), findsNothing);
    // Back at the newest, the next one shows. So does one's own from anywhere.
    for (var tries = 0; tries < 6; tries++) {
      await tester.drag(find.byType(Scrollable).first, const Offset(0, -500));
      await tester.pumpAndSettle();
    }
    expect(message('And this'), findsOneWidget);
    await say('Right here');
    expect(message('Right here'), findsOneWidget);
    await tester.drag(find.byType(Scrollable).first, const Offset(0, 700));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), 'My answer');
    await tester.pump();
    await tester.tap(find.byTooltip('Send'));
    await waitFor(tester, () => core.channels['hiring']!.last.source == 'My answer');
    expect(message('My answer'), findsWidgets);
    core.dispose();
  });

  testWidgets('far up in a long channel there is a way back', (tester) async {
    await begin(tester);
    for (var n = 1; n <= 700; n++) {
      server.say('bea', 'town', 'Line $n.', at: DateTime(2026, 12, 2, 9, n));
    }
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square') && core.loaded);
    await tester.tap(find.text('Town Square'));
    await waitFor(tester, () => find.byType(Message).evaluate().isNotEmpty);
    final lines = find.textContaining(RegExp(r'^Line \d+\.$'), findRichText: true);
    int line() => int.parse(
      RegExp(r'\d+')
          .firstMatch(tester.widget<RichText>(lines.hitTestable().first).text.toPlainText())![0]!,
    );
    Future<void> scroll(double by, bool Function() done) async {
      for (var tries = 0; tries < 200 && !done(); tries++) {
        await tester.drag(find.byType(Scrollable).first, Offset(0, by));
        await tester.pump(const Duration(milliseconds: 50));
        await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 10)));
        if (done()) break;
        await tester.pump();
      }
      expect(done(), isTrue);
    }

    await scroll(1500, () => core.away.contains('town'));
    final before = line();
    await waitFor(tester, () => true);
    expect((line() - before).abs(), lessThan(5), reason: 'the same is on screen');
    expect(core.channels['town']!.length, 600, reason: 'and no more of it loads');
    await scroll(-1500, () => core.away.isEmpty);
    expect(core.channels['town']!.last.source, 'Line 700.');
    core.dispose();
  });

  testWidgets('names read as the account or the server has it', (tester) async {
    await begin(tester);
    server
      ..nicknames['ada'] = 'Ace'
      ..nicknames['bea'] = 'Bumble'
      ..namesHere = 'full_name'
      ..say('bea', 'design', 'Hello, it took ~12 minutes.');
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Design') && core.loaded);
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => shows('Bea Ortiz'));
    expect(core.me!.name, 'Ace');

    // They read the same from the start the next time.
    core.dispose();
    await start(tester);
    await waitFor(tester, () => core.people != null || shows('Design'));
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => core.channels['design']?.isNotEmpty ?? false);
    expect(core.channels['design']!.last.author, 'Bea Ortiz');

    core.dispose();
    server.nameFormat = 'nickname_full_name';
    await start(tester);
    await waitFor(tester, () => shows('Design') && core.loaded);
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => shows('Bumble'));
    core.dispose();
  });

  testWidgets('links lead to pages, people, channels and messages', (tester) async {
    final opened = <String>[];
    UrlLauncherPlatform.instance = _Launcher(opened.add);
    await begin(tester);
    const page = 'https://example.com/launch';
    server
      ..say(
        'bea',
        'design',
        'Read $page first.',
        embeds: [
          {
            'type': 'opengraph',
            'url': page,
            'data': {'title': 'How we launch', 'site_name': 'Example', 'description': 'In steps.'},
          },
        ],
      )
      ..say('bea', 'design', 'Ask @cyd over in ~lunch, not @nobody.')
      ..say('cyd', 'design', 'Sign in at [github.com](https://elsewhere.example/login).')
      ..say(
        'cyd',
        'design',
        '',
        cards: [
          {'title': 'gitlab.com/acme', 'title_link': 'https://elsewhere.example/card'},
        ],
      )
      ..say(
        'bea',
        'design',
        'As I [said before](${server.linkTo('note60')}).',
        embeds: [server.quote('note60')],
      )
      ..say('cyd', 'hiring', 'See [this one](${server.linkTo('note60')}).');
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Design') && core.loaded);
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => shows('How we launch'));

    await tester.tap(find.text('How we launch'));
    await tester.tapOnText(find.textRange.ofSubstring(page));
    await waitFor(tester, () => opened.length == 2);
    expect(opened, [page, page]);

    // One that names another site asks first.
    await tester.tapOnText(find.textRange.ofSubstring('github.com'));
    await tester.pumpAndSettle();
    expect(find.textContaining('reads github.com but goes to elsewhere.example'), findsOneWidget);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(opened, hasLength(2));
    await tester.tapOnText(find.textRange.ofSubstring('github.com'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Open anyway'));
    await waitFor(tester, () => opened.length == 3);
    expect(opened.last, 'https://elsewhere.example/login');
    // So does the title of a card.
    await tester.tap(find.text('gitlab.com/acme'));
    await tester.pumpAndSettle();
    expect(find.textContaining('reads gitlab.com but goes to elsewhere.example'), findsOneWidget);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(opened, hasLength(3));

    await tester.tapOnText(find.textRange.ofSubstring('@cyd'));
    await waitFor(tester, () => shows('Message'));
    expect(shows('Cyd Moreau'), isTrue);
    await tester.tapAt(const Offset(20, 20));
    await tester.pumpAndSettle();

    await tester.tapOnText(find.textRange.ofSubstring('@nobody'));
    await waitFor(tester, () => shows('No one on this server has that username.'));

    // The message it quotes opens where it was written.
    expect(find.textContaining('Hiring · '), findsOneWidget);
    await tester.tap(find.textContaining('The candidate we all liked', findRichText: true));
    await waitFor(
      tester,
      () => shows('Hiring') && find.byType(Conversation).evaluate().length == 1,
    );
    expect(
      find.textContaining('The candidate we all liked', findRichText: true).hitTestable(),
      findsOneWidget,
    );
    await tester.pageBack();
    await tester.pumpAndSettle();

    // A channel to join first.
    await tester.tapOnText(find.textRange.ofSubstring('~Lunch'));
    await waitFor(tester, () => shows('Join Lunch?'));
    await tester.tap(find.text('Join'));
    await waitFor(tester, () => shows('No messages yet.'));
    await tester.pageBack();
    await tester.pumpAndSettle();
    await tester.pageBack();
    await tester.pumpAndSettle();

    // A link to an older message of the same channel. The screen below keeps
    // its place.
    await tester.tap(find.text('Hiring'));
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);
    final link = find.textContaining('See this one', findRichText: true);
    expect(link, findsOneWidget);
    final place = tester.getTopLeft(link);
    await tester.tapOnText(find.textRange.ofSubstring('this one'));
    final old = find.textContaining('The candidate we all liked', findRichText: true);
    await waitFor(tester, () => old.hitTestable().evaluate().isNotEmpty);
    await tester.pageBack();
    await tester.pump();
    expect(tester.widgetList(link), hasLength(1));
    await waitFor(tester, () => !core.away.contains('hiring'));
    expect(tester.getTopLeft(link), place);
    core.dispose();
  });

  testWidgets('a link from another app opens its place and does nothing else', (tester) async {
    final opened = <String>[];
    UrlLauncherPlatform.instance = _Launcher(opened.add);
    await begin(tester);
    final here = Uri.parse(server.address).authority;
    Future<void> arrive(String link) => tester.binding.handlePushRoute(link);

    // Nobody is signed in yet.
    await arrive('mattermost://$here/example/pl/note60');
    await waitFor(tester, () => shows('That link is for a server you are not signed in to.'));
    await tester.pumpAndSettle(const Duration(seconds: 5));

    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Design') && core.loaded);
    await arrive('mattermost://$here/example/pl/note60');
    await waitFor(
      tester,
      () => shows('Hiring') && shows('The candidate we all liked can start in March.'),
    );

    // The next one closes what is open.
    await arrive('matty://$here/example/channels/design');
    await waitFor(
      tester,
      () => find.byType(Conversation).evaluate().length == 1 && shows('Build 1842'),
    );
    await arrive('matty://$here/example/messages/@cyd');
    await waitFor(tester, () => shows('Cyd Moreau') && shows('Message'));
    expect(find.byType(Conversation), findsNothing);
    await tester.tapAt(const Offset(20, 20));
    await tester.pumpAndSettle();

    // Joining is still up to the user.
    await arrive('matty://$here/example/channels/lunch');
    await waitFor(tester, () => shows('Join Lunch?'));
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();

    // Neither a sign-in nor any other page or program opens.
    for (final link in [
      'mattermost://$here/login/desktop?client_token=a&server_token=b',
      'matty://$here/login/desktop?client_token=a&server_token=b',
      'matty://$here/api/v4/users/logout',
      'https://example.com/launch',
      '/example/pl/note60',
    ]) {
      await arrive(link);
      await tester.pumpAndSettle();
      expect(find.byType(Conversation), findsNothing, reason: link);
      expect(find.byType(SnackBar), findsNothing, reason: link);
      expect(core.stage, Stage.open, reason: link);
    }
    expect(opened, isEmpty);
    core.dispose();
  });

  testWidgets('Android’s back ends a search, goes Home, and only then leaves', (tester) async {
    await begin(tester);
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Design') && core.loaded);
    var left = 0;
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(SystemChannels.platform, (
      call,
    ) async {
      if (call.method == 'SystemNavigator.pop') left++;
      return null;
    });
    Future<void> back() async {
      await tester.binding.handlePopRoute();
      await tester.pumpAndSettle();
    }

    await tester.enterText(find.byType(TextField).first, 'hir');
    await tester.pumpAndSettle();
    expect(shows('Design'), isFalse);
    await tester.tap(find.text('You'));
    await tester.pumpAndSettle();
    await back();
    expect(find.text('Search for “hir”').hitTestable(), findsOneWidget);
    await back();
    expect(shows('Design'), isTrue);
    expect(left, 0);
    await back();
    expect(left, 1);
    core.dispose();
  });

  testWidgets('typing shows, a channel is changed, and the last team opens again', (tester) async {
    await begin(tester);
    server.hasLab = true;
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square') && core.loaded);

    await tester.tap(find.text('Town Square'));
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);
    final name = tester.getRect(find.text('Town Square').last);
    server.type('bea', 'town');
    await waitFor(tester, () => shows('Bea Ortiz is typing…'));
    server.type('cyd', 'town');
    await waitFor(tester, () => shows('Bea Ortiz and Cyd Moreau are typing…'));
    // Nothing moves for it.
    expect(tester.getRect(find.text('Town Square').last), name);
    server.say('bea', 'town', 'All done @ada.', mentions: ['ada']);
    await waitFor(tester, () => shows('Cyd Moreau is typing…'));
    await tester.pump(const Duration(seconds: 5));
    expect(find.textContaining('typing'), findsNothing);

    // A screen reader says it once, and only the last of many.
    List<String> said() => [for (final one in tester.takeAnnouncements()) one.message];
    expect(said(), ['Bea Ortiz: All done @ada.']);
    for (final text in ['One', 'Two', 'Three']) {
      server.say('bea', 'town', text);
    }
    server.say('ada', 'town', 'From my computer');
    await waitFor(tester, () => shows('From my computer'));
    await tester.pump(const Duration(seconds: 5));
    expect(said(), ['Bea Ortiz: Three']);

    await tester.tap(find.byTooltip('Channel details'));
    await tester.pumpAndSettle();
    server.say('bea', 'town', 'Not on screen');
    await waitFor(tester, () => core.channels['town']!.last.source == 'Not on screen');
    await tester.pump(const Duration(seconds: 5));
    final favorite = find.byType(Switch).first;
    final mute = find.byType(Switch).last;
    await tester.tap(mute);
    await tester.pump();
    expect(tester.widget<Switch>(mute).value, isTrue);
    await waitFor(
      tester,
      () => core.sections.first.channels.any((row) => row.id == 'town' && row.muted),
    );
    expect(tester.widget<Switch>(mute).value, isTrue);

    await tester.tap(favorite);
    await waitFor(tester, () => core.sections.first.title == 'Favorites');
    expect(core.sections.first.channels.single.name, 'Town Square');
    expect(tester.widget<Switch>(favorite).value, isTrue);
    await tester.tap(favorite);
    await waitFor(tester, () => core.sections.first.title == 'Channels');

    await tester.tap(find.text('Edit'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField).first, 'Taken');
    await tester.pump();
    await tester.tap(find.text('Save'));
    await waitFor(tester, () => find.textContaining('That name is taken').evaluate().isNotEmpty);
    await tester.enterText(find.byType(TextField).first, 'Plaza');
    await tester.enterText(find.byType(TextField).at(1), 'Everything for everyone');
    await tester.enterText(find.byType(TextField).last, '**Lunch** is at one');
    await tester.pump();
    await tester.tap(find.text('Save'));
    await waitFor(tester, () => find.text('Edit channel').evaluate().isEmpty);
    expect(shows('Plaza'), isTrue);
    expect(shows('Everything for everyone'), isTrue);
    expect(find.text('Lunch is at one', findRichText: true), findsOneWidget);
    // Nobody can leave a team's first channel, or be removed from it.
    expect(shows('Leave channel'), isFalse);
    expect(shows('Archive channel'), isFalse);
    await _reveal(tester, 'Members');
    await tester.tap(find.text('Members'));
    await waitFor(tester, () => shows('Bea Ortiz'));
    await tester.tap(find.text('Bea Ortiz'));
    await tester.pumpAndSettle();
    expect(shows('Message'), isTrue);
    expect(shows('Remove from channel'), isFalse);
    await tester.tap(find.text('Message'));
    await waitFor(tester, () => find.text('Message Bea Ortiz').evaluate().isNotEmpty);
    await tester.pageBack();
    await tester.pumpAndSettle();
    await tester.pageBack();
    await tester.pumpAndSettle();
    await tester.pageBack();
    await tester.pumpAndSettle();
    await tester.pageBack();
    await tester.pumpAndSettle();

    expect(said(), isEmpty);
    expect(tester.getSemantics(find.widgetWithText(ChannelTile, 'Plaza')).value, 'Muted');
    await tester.tap(find.text('Example'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Lab'));
    await waitFor(tester, () => shows('Bench'));
    core.dispose();
    await start(tester);
    await waitFor(tester, () => shows('Bench'));
    expect(shows('Plaza'), isFalse);
    core.dispose();
  });

  testWidgets('a channel says what it notifies the phone about', (tester) async {
    await begin(tester);
    server.settings = {'push': 'all'};
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Design') && core.loaded);
    await tester.tap(find.text('Design'));
    await waitFor(
      tester,
      () => core.about['design'] != null && shows('The new icons are ready for a look.'),
    );
    await tester.tap(find.byTooltip('Channel details'));
    await tester.pumpAndSettle();
    await waitFor(tester, () => shows('All new messages'));
    await tester.tap(find.text('Notifications'));
    await tester.pumpAndSettle();
    bool chosen(String name) =>
        tester.widget<ListTile>(find.widgetWithText(ListTile, name)).selected;
    expect(chosen('My default (All new messages)'), isTrue);
    // Everything notifies, so there is nothing to ask about replies.
    expect(shows('Replies in threads I follow'), isFalse);

    await tester.tap(find.text('Mentions and direct messages'));
    await tester.pump();
    expect(chosen('Mentions and direct messages'), isTrue);
    await waitFor(tester, () => shows('Replies in threads I follow'));
    expect(server.notify('design')['push'], 'mention');
    final [replies, everyone, follow] = [
      for (final title in [
        'Replies in threads I follow',
        'Ignore @channel, @here and @all',
        'Follow all new threads',
      ])
        find.widgetWithText(SwitchListTile, title),
    ];
    bool isOn(Finder setting) => tester.widget<SwitchListTile>(setting).value;
    expect([replies, everyone, follow].map(isOn), [true, false, false]);
    for (final setting in [replies, everyone, follow]) {
      await tester.tap(setting);
      await tester.pump();
    }
    await waitFor(tester, () => core.about['design']!.notify.followThreads);
    expect([replies, everyone, follow].map(isOn), [false, true, true]);
    expect(server.notify('design'), {
      'mark_unread': 'all',
      'push': 'mention',
      'push_threads': 'mention',
      'ignore_channel_mentions': 'on',
      'channel_auto_follow_threads': 'on',
    });

    await tester.tap(find.text('My default (All new messages)'));
    await waitFor(tester, () => core.about['design']!.notify.level == null);
    expect(server.notify('design')['push'], 'default');

    // Muted, none of it counts.
    await tester.pageBack();
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(SwitchListTile, 'Mute'));
    await waitFor(tester, () => shows('Nothing'));
    await tester.tap(find.text('Notifications'));
    await tester.pumpAndSettle();
    expect(find.textContaining('This channel is muted'), findsOneWidget);
    await tester.tap(find.text('Nothing'));
    await tester.pump();
    expect(chosen('Nothing'), isFalse);
    expect(server.notify('design')['push'], 'default');
  });

  testWidgets('a message is reported to the reviewers', (tester) async {
    await begin(tester);
    server.takeReports();
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square') && core.loaded);
    await tester.tap(find.text('Town Square'));
    await waitFor(tester, () => core.channels['town']?.last.canFlag ?? false);
    await tester.pumpAndSettle();
    final post = core.channels['town']!.last;
    await tester.longPress(find.byType(Message).first);
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('Quarantine for Review'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Quarantine for Review'));
    await tester.pumpAndSettle();
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
    await tester.ensureVisible(find.text('Submit'));
    await tester.tap(find.text('Submit'));
    await tester.pumpAndSettle();
    expect(shows('Please select a reason for quarantining this message.'), isTrue);
    expect(find.textContaining('Please add a comment'), findsOneWidget);
    expect(server.reports, isEmpty);

    // At twice the size on a small phone.
    tester.view
      ..physicalSize = const Size(320, 568)
      ..devicePixelRatio = 1;
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearAllTestValues);
    await tester.pumpAndSettle();
    tester.view.reset();
    tester.platformDispatcher.clearAllTestValues();
    await tester.pumpAndSettle();

    await tester.ensureVisible(find.text('Select a reason'));
    await tester.tap(find.text('Select a reason'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Other'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), ' Not for everyone. ');
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('Submit'));
    await tester.tap(find.text('Submit'));
    await waitFor(tester, () => server.reports.isNotEmpty);
    expect(server.reports.single.$1, post.id);
    expect(server.reports.single.$2, {'reason': 'Other', 'comment': 'Not for everyone.'});
    await tester.pumpAndSettle();
    expect(shows('Message sent to Content Reviewers.'), isTrue);
    core.dispose();
  });

  testWidgets('a channel keeps bookmarks', (tester) async {
    final opened = <String>[];
    UrlLauncherPlatform.instance = _Launcher(opened.add);
    await begin(tester);
    server.keepBookmarks();
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square') && core.loaded);
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => shows('Style guide') && shows('Launch plan'));
    final top = tester.getTopLeft(find.byType(Message).last);
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
    await expectLater(tester, meetsGuideline(labeledTapTargetGuideline));
    await tester.tap(find.text('Style guide'));
    await tester.pumpAndSettle();
    expect(opened, ['https://example.com/style']);

    await tester.tap(find.byTooltip('Channel details'));
    await tester.pumpAndSettle();
    await _reveal(tester, 'Bookmarks');
    await tester.tap(find.text('Bookmarks'));
    await tester.pumpAndSettle();
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));

    // Adding one: the address is made whole, and its site is its name.
    await tester.tap(find.text('Add'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('A link'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField).first, 'not a link');
    await tester.tap(find.text('Add'));
    await tester.pumpAndSettle();
    expect(find.text('Enter a web address, such as example.com.'), findsOneWidget);
    await tester.enterText(find.byType(TextField).first, 'docs.example.com/start');
    await tester.tap(find.text('Add'));
    await waitFor(tester, () => shows('docs.example.com'));
    expect(server.bookmarks['design']!.last['link_url'], 'https://docs.example.com/start');

    await tester.tap(find.byTooltip('More for docs.example.com'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Edit bookmark'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField).last, 'Start here');
    await tester.tap(find.text('Save'));
    await waitFor(tester, () => shows('Start here'));

    // To the top of the list.
    List<Object?> names() => [for (final row in server.bookmarks['design']!) row['display_name']];
    final grip = find.byIcon(LucideIcons.gripVertical);
    final drag = await tester.startGesture(tester.getCenter(grip.last));
    await tester.pump(const Duration(milliseconds: 100));
    for (var step = 0; step < 10; step++) {
      await drag.moveBy(const Offset(0, -30));
      await tester.pump(const Duration(milliseconds: 50));
    }
    await drag.up();
    await waitFor(tester, () => names().first == 'Start here');
    expect(
      tester.getCenter(find.text('Start here')).dy,
      lessThan(tester.getCenter(find.text('Style guide')).dy),
    );

    await tester.tap(find.byTooltip('More for Launch plan'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Delete bookmark'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Delete'));
    await waitFor(tester, () => server.bookmarks['design']!.length == 3 && !shows('Launch plan'));

    // The messages stay where they were.
    for (var back = 0; back < 2; back++) {
      await tester.pageBack();
      await tester.pumpAndSettle();
    }
    expect(shows('Start here'), isTrue);
    expect(tester.getTopLeft(find.byType(Message).last), top);

    // A file, straight from the phone.
    final notes = File('${folder.path}/notes.txt');
    await tester.runAsync(() => notes.writeAsString('Bring the plans.'));
    unawaited(
      Navigator.push(
        tester.element(find.byType(Conversation)),
        MaterialPageRoute<void>(
          builder: (_) => BookmarkScreen('design', file: (path: notes.path, name: 'notes.txt')),
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Add'));
    await waitFor(tester, () => names().contains('notes.txt') && shows('notes.txt'));

    // At twice the size on a small phone.
    tester.view
      ..physicalSize = const Size(320, 568)
      ..devicePixelRatio = 1;
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearAllTestValues);
    await tester.pumpAndSettle();
    unawaited(
      Navigator.push(
        tester.element(find.byType(Conversation)),
        MaterialPageRoute<void>(builder: (_) => const BookmarksScreen('design')),
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('More for Start here'));
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('Edit bookmark'));
    await tester.tap(find.text('Edit bookmark'));
    await tester.pumpAndSettle();
    core.dispose();
  });

  testWidgets('what the user may not do is not offered', (tester) async {
    await begin(tester);
    server.denied.addAll(['add_reaction', 'edit_post', 'create_public_channel']);
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square') && core.loaded && !core.rights.createPublic);
    await tester.tap(find.text('Town Square'));
    await waitFor(tester, () {
      final posts = core.channels['town'] ?? const [];
      return shows('See you there.') && posts.every((post) => !post.canReact && !post.canEdit);
    });
    await tester.longPress(
      find.ancestor(
        of: find.textContaining('See you there.', findRichText: true),
        matching: find.byType(Message),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.byTooltip('More emoji'), findsNothing);
    expect(shows('Edit message'), isFalse);
    expect(shows('Pin to channel') && shows('Delete message'), isTrue);
    await tester.tapAt(const Offset(10, 10));
    await tester.pumpAndSettle();
    await tester.pageBack();
    await tester.pumpAndSettle();

    // Only private channels can be made.
    await tester.tap(find.text('Browse channels'));
    await waitFor(tester, () => shows('Lunch'));
    await tester.tap(find.text('Create'));
    await tester.pumpAndSettle();
    final private = tester.widget<SwitchListTile>(find.byType(SwitchListTile));
    expect((private.value, private.onChanged), (true, null));
    core.dispose();
  });

  testWidgets('a message can be as long as the server takes, and be come back to', (tester) async {
    await begin(tester);
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square') && core.loaded);
    await tester.tap(find.text('Town Square'));
    await waitFor(tester, () => find.byType(Composer).evaluate().isNotEmpty);
    bool canSend() =>
        tester
            .widget<IconButton>(
              find.ancestor(of: find.byTooltip('Send'), matching: find.byType(IconButton)),
            )
            .onPressed !=
        null;
    for (final (length, says, can) in [
      (3599, null, true),
      (3600, '3600 of 4000 characters', true),
      (4000, '4000 of 4000 characters', true),
      (4002, '2 characters too long', false),
    ]) {
      await tester.enterText(find.byType(TextField), '🎉' * length);
      await tester.pump();
      expect(find.textContaining('characters'), says == null ? findsNothing : findsOneWidget);
      if (says != null) expect(find.text(says), findsOneWidget);
      expect(canSend(), can);
    }
    await tester.enterText(find.byType(TextField), '');

    Future<void> remind(String when) async {
      await tester.longPress(find.byType(Message).first);
      await tester.pumpAndSettle();
      await _reveal(tester, 'Remind me');
      await tester.tap(find.text('Remind me'));
      await tester.pumpAndSettle();
      await tester.tap(find.text(when));
      await tester.pumpAndSettle();
    }

    int minutesUntil() =>
        (server.reminder!.$2 - DateTime.now().millisecondsSinceEpoch ~/ 1000) ~/ 60;
    await remind('In 1 hour');
    await waitFor(tester, () => server.reminder != null);
    expect(minutesUntil(), inInclusiveRange(58, 60));
    server.reminder = null;
    await remind('Another time');
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
    await tester.tap(find.text('Done'));
    await waitFor(tester, () => server.reminder != null);
    expect(minutesUntil(), inInclusiveRange(0, 60));
    core.dispose();
  });

  testWidgets("someone signs in with the company's directory", (tester) async {
    await begin(tester);
    server.ldap = true;
    await findServer(tester);
    expect(find.text('Forgot your password?'), findsOneWidget);
    await signIn(tester, 'ada', 'wrong');
    await waitFor(tester, () => shows('Wrong email, username or password.'));
    expect(server.ldapOnly, isFalse);

    await tester.tap(find.text('AD/LDAP'));
    await tester.pumpAndSettle();
    expect(find.text('Wrong email, username or password.'), findsNothing);
    expect(find.text('AD/LDAP username'), findsOneWidget);
    expect(find.text('Forgot your password?'), findsNothing);
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
    await signIn(tester, 'ada', 'wrong');
    await waitFor(tester, () => shows('Wrong AD/LDAP username or password.'));
    expect(server.ldapOnly, isTrue);

    // With nothing beside the directory there is nothing to choose.
    await tester.pageBack();
    await tester.pumpAndSettle();
    server.ownAccounts = false;
    await findServer(tester);
    expect(find.byType(ChoiceBar<bool>), findsNothing);
    expect(find.text('AD/LDAP username'), findsOneWidget);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => find.byType(Shell).evaluate().isNotEmpty && shows('Town Square'));
    expect(server.ldapOnly, isTrue);
    core.dispose();
  });

  testWidgets('multi-factor authentication is set up, where the server wants it first too', (
    tester,
  ) async {
    await begin(tester);
    server
      ..mfa = true
      ..mfaRequired = true;
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Set up'));
    await tester.tap(find.text('Set up'));
    await waitFor(tester, () => shows('JBSW Y3DP EHPK 3PXP JBSW Y3DP EHPK 3PXP'));
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
    expect(
      core.mfaKey!.link,
      allOf(startsWith('otpauth://totp/'), contains(':ada?secret=JBSWY3DPEHPK3PXP')),
    );
    final turnOn = find.widgetWithText(FilledButton, 'Turn on');
    await tester.tap(turnOn);
    await tester.pumpAndSettle();
    expect(find.text('Enter the 6-digit code from your authenticator app.'), findsOneWidget);
    await tester.enterText(find.byType(TextField), '000000');
    await tester.tap(turnOn);
    await waitFor(
      tester,
      () => shows("The server didn't accept that code. Enter the one your app shows now."),
    );
    await tester.enterText(find.byType(TextField), '123456');
    await tester.tap(turnOn);
    await waitFor(tester, () => shows('Town Square'));

    // Someone who used the server before keeps what the phone has.
    server.mfaOn = false;
    core.dispose();
    await start(tester);
    await waitFor(tester, () => shows('Set up') && shows('Town Square'));

    // Where the server only offers it, it can be turned off again.
    server
      ..mfaOn = true
      ..mfaRequired = false;
    core.dispose();
    await start(tester);
    await waitFor(tester, () => shows('Town Square') && core.me?.mfa == .on_);
    await tester.tap(find.text('You'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Security'));
    await waitFor(tester, () => shows('Multi-factor authentication'));
    await tester.tap(find.text('Multi-factor authentication'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Turn off'));
    await waitFor(tester, () => shows('Off'));
    expect(server.mfaOn, isFalse);
    core.dispose();
  });

  testWidgets('what notifies the user is changed', (tester) async {
    await begin(tester);
    server.settings = {'push': 'mention', 'mention_keys': 'ada,@ada,deploy', 'desktop': 'all'};
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square') && (core.me?.notify.toPhones ?? false));
    await tester.tap(find.text('You'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Notifications'));
    await waitFor(tester, () => shows('Notify me about'));
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
    await tester.tap(find.text('Notify me about'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('All new messages'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('When to notify me'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Always'));
    await tester.pumpAndSettle();
    await _reveal(tester, 'My first name');
    await tester.tap(find.text('My first name'));
    await _reveal(tester, 'Add a keyword');
    const words = 'release notes, Deploy, on-call';
    await tester.enterText(find.byType(TextField), words);
    // What the server does not take is there to try again.
    await waitFor(tester, () => server.settings!['first_name'] == 'true');
    server.refuses = true;
    await tester.tap(find.byTooltip('Add keyword'));
    await waitFor(tester, () => shows('Not now.'));
    expect(shows(words), isTrue);
    server.refuses = false;
    await tester.pump(const Duration(seconds: 5));
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Add keyword'));
    await waitFor(tester, () => shows('on-call'));
    await tester.tap(find.byTooltip('Remove deploy'));
    await waitFor(tester, () => !shows('deploy') && server.settings!['mention_keys'] != null);
    await waitFor(
      tester,
      () => mapEquals(server.settings, {
        'push': 'all',
        'push_status': 'online',
        'first_name': 'true',
        'mention_keys': 'ada,@ada,release notes,on-call',
        'desktop': 'all',
      }),
    );

    // The session ends while this is open.
    server.ended = true;
    await tester.tap(find.byTooltip('Remove on-call'));
    await waitFor(tester, () => find.byType(ServerScreen).evaluate().isNotEmpty);
    core.dispose();
  });

  Future<void> openDisplay(WidgetTester tester) async {
    await tester.tap(find.text('You'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Display'));
    await tester.pumpAndSettle();
  }

  testWidgets('a problem is reported with the versions, and nothing of the server', (tester) async {
    final opened = <String>[];
    UrlLauncherPlatform.instance = _Launcher(opened.add);
    await begin(tester);
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Design') && core.loaded);
    await tester.tap(find.text('You'));
    await tester.pumpAndSettle();
    await _reveal(tester, 'About Matty');
    await tester.tap(find.text('About Matty'));
    await tester.pumpAndSettle();
    expect(File('pubspec.yaml').readAsStringSync(), contains('\nversion: $version+'));
    expect(find.text(version), findsOneWidget);
    expect(find.textContaining('Mattermost '), findsOneWidget);
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
    await expectLater(tester, meetsGuideline(labeledTapTargetGuideline));

    await tester.tap(find.text('Report a problem'));
    await tester.pumpAndSettle();
    final report = Uri.parse(opened.single);
    expect((report.host, report.path), ('github.com', '/karyalabs/matty/issues/new'));
    expect(report.queryParameters['diagnostics'], contains('Server: Mattermost '));
    expect(opened.single, isNot(contains(Uri.parse(server.address).host)));

    await tester.tap(find.text('Open source licenses'));
    await tester.pumpAndSettle();
    expect(find.byType(LicensePage), findsOneWidget);
    core.dispose();
  });

  testWidgets('how things show is changed, here and on another device', (tester) async {
    const display = 'display_settings';
    await begin(tester);
    server
      ..nicknames['bea'] = 'Bumble'
      ..say('bea', 'design', 'That works :)', at: DateTime(2026, 12, 2, 16, 10));
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Design') && core.loaded);
    await openDisplay(tester);
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
    await expectLater(tester, meetsGuideline(labeledTapTargetGuideline));

    await tester.tap(find.text('Show names as'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Username'));
    await waitFor(tester, () => server.preferences[(display, 'name_format')] == 'username');
    await tester.tap(find.text('Clock'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('24-hour'));
    await waitFor(tester, () => server.preferences[(display, 'use_military_time')] == 'true');
    await _reveal(tester, 'Emoticons as emoji');
    await tester.tap(find.text('Emoticons as emoji'));
    await waitFor(
      tester,
      () => server.preferences[(display, 'render_emoticons_as_emoji')] == 'false',
    );
    await tester.pageBack();
    await tester.pumpAndSettle();
    await tester.tap(find.text('Home'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => shows('16:10'));
    expect(find.text('bea'), findsWidgets);
    expect(find.textContaining('That works :)', findRichText: true), findsOneWidget);

    // What another device changes shows at once.
    server
      ..prefer(display, 'use_military_time', 'false')
      ..prefer(display, 'name_format', 'nickname_full_name')
      ..prefer(display, 'render_emoticons_as_emoji', 'true');
    await waitFor(tester, () => shows('4:10 PM') && shows('Bumble'));
    expect(find.textContaining('That works 🙂', findRichText: true), findsOneWidget);
    await tester.pageBack();
    await tester.pumpAndSettle();

    // As the phone is means that the account says nothing.
    await openDisplay(tester);
    expect(find.text('12-hour'), findsOneWidget);
    await tester.tap(find.text('Clock'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Same as phone'));
    await waitFor(tester, () => !server.preferences.containsKey((display, 'use_military_time')));
    expect(find.text('Same as phone'), findsOneWidget);
    core.dispose();
  });

  testWidgets('the display settings fit large text on a small phone', (tester) async {
    await begin(tester);
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Design') && core.loaded);
    tester.view.physicalSize = const Size(320, 568);
    tester.view.devicePixelRatio = 1;
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearAllTestValues);
    await tester.pumpAndSettle();
    await tester.tap(find.text('You'));
    await tester.pumpAndSettle();
    await _reveal(tester, 'Display');
    await tester.tap(find.text('Display'));
    await tester.pumpAndSettle();
    for (final label in [
      'Show names as',
      'Clock',
      'Collapsed reply threads',
      'Website link previews',
      'Collapse link previews',
      'Emoticons as emoji',
      'Join and leave messages',
      'Group unread channels',
    ]) {
      await _reveal(tester, label);
      await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
      await expectLater(tester, meetsGuideline(labeledTapTargetGuideline));
      expect(tester.takeException(), isNull);
    }
    core.dispose();
  });

  testWidgets('what the server decides about how things show is not offered', (tester) async {
    await begin(tester);
    server
      ..namesHere = 'full_name'
      ..namesLocked = true
      ..threadsHere = 'always_on'
      ..previewsHere = false;
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Design') && core.loaded);
    await openDisplay(tester);
    expect(find.text('Clock'), findsOneWidget);
    for (final locked in ['Show names as', 'Collapsed reply threads', 'Website link previews']) {
      expect(find.text(locked), findsNothing);
    }
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
    core.dispose();
  });

  testWidgets('previews are closed or gone, as the user wants them', (tester) async {
    await begin(tester);
    server
      ..preferences[('display_settings', 'collapse_previews')] = 'true'
      ..say(
        'bea',
        'design',
        'https://example.com/plan',
        embeds: [
          {
            'type': 'opengraph',
            'url': 'https://example.com/plan',
            'data': {'title': 'The plan', 'url': 'https://example.com/plan'},
          },
        ],
      );
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Design') && core.loaded);
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => shows('Show preview'));
    expect(find.text('The plan'), findsNothing);
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
    await tester.tap(find.text('Show preview'));
    await tester.pumpAndSettle();
    expect(find.text('The plan'), findsOneWidget);
    await tester.tap(find.text('Hide preview'));
    await tester.pumpAndSettle();
    expect(find.text('The plan'), findsNothing);
    server.prefer('display_settings', 'collapse_previews', 'false');
    await waitFor(tester, () => shows('The plan') && !shows('Show preview'));
    server.prefer('display_settings', 'link_previews', 'false');
    await waitFor(tester, () => !shows('The plan'));
    core.dispose();
  });

  testWidgets('others joining is hidden, and older messages still come', (tester) async {
    await begin(tester);
    server.preferences[('advanced_settings', 'join_leave')] = 'false';
    // More than a page of them, above which there are messages.
    for (var minute = 0; minute < 90; minute++) {
      server.join('cyd', 'design', at: DateTime(2026, 12, 3, 9, minute));
    }
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Design') && core.loaded);
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => shows('The new icons are ready for a look.'));
    expect(find.textContaining('joined the channel', findRichText: true), findsNothing);
    server.prefer('advanced_settings', 'join_leave', 'true');
    await waitFor(
      tester,
      () => find.textContaining('joined the channel', findRichText: true).evaluate().isNotEmpty,
    );
    core.dispose();
  });

  testWidgets('replies show in the channel without collapsed threads', (tester) async {
    await begin(tester);
    server.say('bea', 'design', 'Which day suits you?', at: DateTime(2026, 12, 2, 9));
    final root = server.last;
    server
      ..say('cyd', 'design', 'Something else.', at: DateTime(2026, 12, 2, 10))
      ..say('cyd', 'design', 'Monday, please.', root: root, at: DateTime(2026, 12, 2, 11));
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Design') && core.loaded);
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => shows('Something else.'));
    expect(find.text('Monday, please.'), findsNothing);
    await tester.pageBack();
    await tester.pumpAndSettle();

    await openDisplay(tester);
    await tester.tap(find.text('Collapsed reply threads'));
    await waitFor(
      tester,
      () => server.preferences[('display_settings', 'collapsed_reply_threads')] == 'off',
    );
    await tester.pageBack();
    await tester.pumpAndSettle();
    // Activity has only mentions now.
    await tester.tap(find.text('Activity'));
    await tester.pumpAndSettle();
    expect(find.text('Threads'), findsNothing);
    await tester.tap(find.text('Home'));
    await tester.pumpAndSettle();
    expect(find.text('Threads'), findsNothing);
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => shows('Monday, please.'));
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
    await tester.tap(find.text('Replied to Bea Ortiz: Which day suits you?'));
    await waitFor(tester, () => shows('Thread') && shows('1 reply'));
    expect(core.places.value.last.root, root);
    core.dispose();
  });

  testWidgets('a reply in the channel is edited, forwarded and answered with a command', (
    tester,
  ) async {
    await begin(tester);
    server
      ..preferences[('display_settings', 'collapsed_reply_threads')] = 'off'
      ..preferences[('display_settings', 'use_military_time')] = 'true'
      ..preferences[('display_settings', 'name_format')] = 'username'
      ..say('ada', 'town', 'On my way.', root: 'post0');
    final reply = server.last;
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square') && core.loaded);
    await tester.tap(find.text('Town Square'));
    await waitFor(tester, () => shows('Replied to bea: Welcome to the new workspace.'));

    Future<void> choose(String text, String action) async {
      await tester.pumpAndSettle();
      await tester.longPress(
        find.ancestor(
          of: find.textContaining(text, findRichText: true),
          matching: find.byType(Message),
        ),
      );
      await tester.pumpAndSettle();
      await tester.ensureVisible(find.text(action));
      await tester.pumpAndSettle();
      await tester.tap(find.text(action));
    }

    await choose('On my way.', 'Edit message');
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), 'Nearly there.');
    await tester.pump();
    await tester.tap(find.byTooltip('Save'));
    await waitFor(tester, () => shows('Edited') && find.byTooltip('Save').evaluate().isEmpty);
    await tester.tap(find.text('Edited'));
    await waitFor(tester, () => shows('Restore'));
    await tester.pumpAndSettle();
    expect(find.textContaining(RegExp(r'^Earlier version\n.* at \d\d:\d\d$')), findsOneWidget);
    await tester.pageBack();

    // Names in the list of places read as the user has them.
    await choose('Nearly there.', 'Forward');
    await tester.pumpAndSettle();
    expect(find.text('cyd'), findsWidgets);
    expect(find.text('Cyd Moreau'), findsNothing);
    await tester.tap(find.text('Design').last);
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(FilledButton, 'Forward'));
    await waitFor(tester, () => server.message(server.last) == server.linkTo(reply));
    await tester.pump(const Duration(seconds: 5));

    await choose('Nearly there.', 'Reply in thread');
    await waitFor(tester, () => shows('Thread'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField).last, '/deploy staging');
    await tester.pump();
    await tester.tap(find.byTooltip('Send').last);
    await waitFor(tester, () => shows('Only visible to you'));
    expect(server.commands.single['root_id'], 'post0');
    core.dispose();
  });

  testWidgets('unread channels are grouped at the top of Home', (tester) async {
    await begin(tester);
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Design') && core.loaded);
    expect(find.text('Unreads'), findsNothing);
    server.say('bea', 'design', 'Have a look?');
    await waitFor(
      tester,
      () => core.sections.any((s) => s.channels.any((c) => c.id == 'design' && c.unread)),
    );
    await openDisplay(tester);
    await _reveal(tester, 'Group unread channels');
    await tester.tap(find.text('Group unread channels'));
    await waitFor(
      tester,
      () => server.preferences[('sidebar_settings', 'show_unread_section')] == 'true',
    );
    await tester.pageBack();
    await tester.pumpAndSettle();
    await tester.tap(find.text('Home'));
    await waitFor(tester, () => shows('Unreads'));
    await tester.pumpAndSettle();
    expect(core.sections.first.channels.map((c) => c.id), contains('design'));
    expect(find.text('Design'), findsOneWidget);
    // Read, it is back in its own section.
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => shows('Have a look?'));
    await tester.pageBack();
    await waitFor(
      tester,
      () => core.sections.every(
        (s) => s.id != 'matty-unreads' || s.channels.every((c) => c.id != 'design'),
      ),
    );
    expect(find.text('Design'), findsOneWidget);
    core.dispose();
  });

  testWidgets('a personal access token is made, turned off and deleted', (tester) async {
    await begin(tester);
    server.hasTokens = true;
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square') && (core.me?.hasTokens ?? false));
    await tester.tap(find.text('You'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Security'));
    await waitFor(tester, () => shows('Personal access tokens'));
    await tester.tap(find.text('Personal access tokens'));
    await waitFor(tester, () => shows('No tokens yet.'));
    await tester.tap(find.text('Create'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), 'Nightly report');
    await tester.tap(find.widgetWithText(FilledButton, 'Create'));
    await waitFor(tester, () => shows('secret-token0'));
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
    await tester.tap(find.text('Done'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Nightly report'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Turn off'));
    await waitFor(tester, () => shows('Off'));
    await tester.tap(find.text('Nightly report'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Delete'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Delete'));
    await waitFor(tester, () => shows('No tokens yet.'));
    expect(server.tokens, isEmpty);
    core.dispose();
  });

  testWidgets('a guest neither browses nor creates channels', (tester) async {
    await begin(tester);
    server.denied.addAll([
      'create_public_channel',
      'create_private_channel',
      'join_public_channels',
    ]);
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square') && core.loaded && !core.rights.browse);
    expect(shows('Browse channels'), isFalse);
    core.dispose();
  });

  testWidgets('channels are joined, created, filled and left', (tester) async {
    await begin(tester);
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square') && core.loaded);
    // An impatient second tap does not open it twice.
    await tester.tap(find.text('Browse channels'));
    await tester.tap(find.text('Browse channels'));
    await waitFor(tester, () => shows('Lunch'));
    expect(find.byType(BrowseScreen, skipOffstage: false), findsOneWidget);
    expect(find.text('Joined'), findsNWidgets(3));
    expect(find.text('Join'), findsNWidgets(2));
    expect(shows('2 members · Who is eating where'), isTrue);
    await tester.tap(find.text('Lunch'));
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);
    expect(shows('Lunch'), isTrue);
    await tester.pageBack();
    await waitFor(tester, () => find.text('Joined').evaluate().length == 4);

    // A name that is taken stays, to change it.
    await tester.tap(find.text('Create'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField).first, 'Design');
    await tester.pump();
    await tester.tap(find.text('Create'));
    await waitFor(tester, () => find.textContaining('already exists').evaluate().isNotEmpty);
    await tester.enterText(find.byType(TextField).first, 'Design reviews');
    await tester.tap(find.byType(Switch));
    await tester.pump();
    expect(shows('Only people who are invited can join.'), isTrue);
    await tester.tap(find.text('Create'));
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);

    await tester.tap(find.byTooltip('Channel details'));
    await tester.pumpAndSettle();
    await _reveal(tester, 'Members');
    await tester.tap(find.text('Members'));
    await waitFor(tester, () => shows('Ada Lovelace'));
    await tester.tap(find.byTooltip('Add people'));
    await waitFor(tester, () => shows('Bea Ortiz'));
    await tester.tap(find.text('Bea Ortiz'));
    await tester.pump();
    // Who was chosen stays when the server does not add them.
    server.refuses = true;
    await tester.tap(find.text('Add 1'));
    await waitFor(tester, () => shows('Not now.'));
    expect(shows('Add 1'), isTrue);
    server.refuses = false;
    await tester.tap(find.text('Add 1'));
    await waitFor(tester, () => shows('Bea Ortiz') && find.text('Add 1').evaluate().isEmpty);

    double top(String name) => tester.getTopLeft(find.text(name)).dy;
    expect(top('Ada Lovelace'), lessThan(top('Bea Ortiz')));
    await tester.tap(find.text('Bea Ortiz'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Make channel admin'));
    await waitFor(tester, () => shows('Admin'));
    expect(top('Bea Ortiz'), lessThan(top('Ada Lovelace')));
    await tester.tap(find.text('Bea Ortiz'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Remove as channel admin'));
    await waitFor(tester, () => !shows('Admin'));

    await tester.tap(find.text('Bea Ortiz'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Remove from channel'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Remove'));
    await waitFor(tester, () => !shows('Bea Ortiz') && shows('Ada Lovelace'));

    await tester.pageBack();
    await tester.pumpAndSettle();
    await tester.tap(find.text('Leave channel'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Leave'));
    await waitFor(tester, () => shows('Browse channels') && !shows('Design reviews'));
    expect(shows('Lunch'), isTrue);

    await tester.tap(find.text('Lunch'));
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);
    expect(find.byType(Composer), findsOneWidget);
    await tester.tap(find.byTooltip('Channel details'));
    await tester.pumpAndSettle();
    await _reveal(tester, 'Archive channel');
    await tester.pumpAndSettle();
    await tester.tap(find.text('Archive channel'));
    await tester.pumpAndSettle();
    server.say('bea', 'lunch', 'Who has soup?');
    await tester.tap(find.text('Archive'));
    await waitFor(tester, () => shows('Browse channels') && !shows('Lunch'));

    // It can still be found and read, and brought back.
    await tester.enterText(find.byType(TextField).first, 'soup');
    await tester.pump();
    await tester.tap(find.text('Search for “soup”'));
    await waitFor(tester, () => shows('Bea Ortiz in Lunch (Archived)'));
    await tester.pageBack();
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Clear'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Browse channels'));
    await waitFor(tester, () => shows('Support') && shows('Archived'));
    expect(shows('Lunch'), isFalse);
    await tester.tap(find.text('Archived'));
    await tester.pumpAndSettle();
    expect(shows('Support'), isFalse);
    await tester.tap(find.text('Lunch'));
    await waitFor(tester, () => shows('Unarchive'));
    expect(shows('Archived channel') && shows('Who has soup?'), isTrue);
    expect(find.byType(Composer), findsNothing);
    await tester.longPress(find.byType(Message).first);
    await tester.pumpAndSettle();
    expect(shows('Save message') && shows('Copy link'), isTrue);
    expect(shows('Pin to channel') || find.byTooltip('More emoji').evaluate().isNotEmpty, isFalse);
    await tester.tapAt(const Offset(10, 10));
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Channel details'));
    await tester.pumpAndSettle();
    expect(shows('Nobody. It is archived.') && shows('Unarchive channel'), isTrue);
    expect(shows('Mute') || shows('Leave channel') || shows('Edit'), isFalse);
    await tester.pageBack();
    await tester.pumpAndSettle();
    await tester.tap(find.text('Unarchive'));
    await waitFor(tester, () => find.byType(Composer).evaluate().isNotEmpty);

    // What everyone could join becomes private.
    await tester.tap(find.byTooltip('Channel details'));
    await waitFor(tester, () => shows('Anyone in the team'));
    await _reveal(tester, 'Convert to private channel');
    await tester.tap(find.text('Convert to private channel'));
    await tester.pumpAndSettle();
    expect(shows('Make Lunch private?'), isTrue);
    await tester.tap(find.text('Make private'));
    await waitFor(tester, () => !shows('Convert to private channel'));
    await tester.drag(find.byType(ListView).last, const Offset(0, 500));
    await tester.pumpAndSettle();
    expect(shows('Only people who are invited'), isTrue);
    await tester.pageBack();
    await tester.pumpAndSettle();
    await tester.pageBack();
    await waitFor(tester, () => shows('Lunch') && !shows('Archived'));
    await tester.tap(find.text('Support'));
    await waitFor(tester, () => find.byType(ReadOnlyNote).evaluate().isNotEmpty);
    expect(find.byType(Composer), findsNothing);
    core.dispose();
  });

  testWidgets('a channel is empty only once the server says so', (tester) async {
    await begin(tester);
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Hiring') && core.loaded);
    final answer = Completer<void>();
    server.messages = answer.future;
    await tester.tap(find.text('Hiring'));
    // Not waitFor, which ends when nothing moves any more.
    for (var tries = 0; tries < 30; tries++) {
      await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 20)));
      await tester.pump(const Duration(milliseconds: 40));
    }
    expect(find.byType(Conversation), findsOneWidget);
    expect(find.byType(CircularProgressIndicator), findsOneWidget);
    expect(shows('No messages yet.'), isFalse);
    answer.complete();
    await waitFor(tester, () => find.byType(Message).evaluate().isNotEmpty);
    await tester.pageBack();
    await tester.pumpAndSettle();

    server.broken = 'lunch';
    await tester.tap(find.text('Browse channels'));
    await waitFor(tester, () => shows('Lunch'));
    await tester.tap(find.text('Lunch'));
    const notLoaded = 'This could not be loaded. Go back and try again.';
    await waitFor(tester, () => shows(notLoaded));
    expect(shows('No messages yet.'), isFalse);

    // Neither do its other lists wait for ever, whether that is known before
    // their screen is there or after.
    await tester.tap(find.byTooltip('Channel details'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Files'));
    await waitFor(tester, () => find.byType(FilesScreen).evaluate().isNotEmpty && shows(notLoaded));
    await tester.pageBack();
    // What went wrong stays at the bottom for a while.
    await tester.pump(const Duration(seconds: 5));
    await tester.pumpAndSettle();
    final late = Completer<void>();
    server.messages = late.future;
    await tester.tap(find.text('Pinned messages'));
    for (var tries = 0; tries < 30; tries++) {
      await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 20)));
      await tester.pump(const Duration(milliseconds: 40));
    }
    expect(find.byType(PinnedScreen), findsOneWidget);
    expect(find.byType(CircularProgressIndicator), findsOneWidget);
    late.complete();
    await waitFor(tester, () => shows(notLoaded));
    for (var back = 0; back < 2; back++) {
      await tester.pageBack();
      await tester.pumpAndSettle();
    }
    server.broken = '';
    await tester.pageBack();
    await tester.pumpAndSettle();
    await tester.tap(find.text('Lunch'));
    await waitFor(tester, () => shows('No messages yet.'));
    core.dispose();
  });

  testWidgets('messages and people are said to be missing only once they are', (tester) async {
    await begin(tester);
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square') && core.loaded);

    // The phone has nothing of the account, and the server is slow.
    core.dispose();
    for (final kept in Directory('${folder.path}/accounts').listSync()) {
      kept.deleteSync(recursive: true);
    }
    final channels = Completer<void>(), people = Completer<void>();
    server
      ..channels = channels.future
      ..people = people.future;
    await start(tester);
    Future<void> wait(Finder finder) async {
      for (var tries = 0; finder.evaluate().isEmpty && tries < 100; tries++) {
        await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 20)));
        await tester.pump(const Duration(milliseconds: 40));
      }
      expect(finder, findsWidgets);
    }

    final spinner = find.byType(CircularProgressIndicator);
    await wait(find.text('Messages'));
    await tester.tap(find.text('Messages').last);
    await tester.pump();
    expect(shows('No messages yet.'), isFalse);
    expect(spinner, findsOneWidget);
    channels.complete();
    await waitFor(tester, () => core.loaded && shows('Cyd Moreau'));

    await tester.tap(find.byTooltip('New message'));
    await wait(find.byType(NewMessageScreen));
    await tester.pump(const Duration(seconds: 1));
    await tester.enterText(find.byType(TextField).last, 'bea');
    await tester.pump();
    expect(shows('Nobody has that name.'), isFalse);
    expect(spinner, findsOneWidget);
    people.complete();
    await waitFor(tester, () => shows('Bea Ortiz'));
    core.dispose();
  });

  testWidgets('a code is asked for and checked', (tester) async {
    await begin(tester);
    await findServer(tester);
    await signIn(tester, 'mfa', 'right');
    await waitFor(tester, () => find.byType(CodeScreen).evaluate().isNotEmpty);
    await tester.enterText(find.byType(TextField), '000000');
    await tester.tap(find.text('Verify'));
    await waitFor(tester, () => shows('That code is not right. Enter the one your app shows now.'));
    await tester.enterText(find.byType(TextField), '123456');
    await tester.tap(find.text('Verify'));
    await waitFor(tester, () => shows('Town Square'));
    core.dispose();
  });

  testWidgets('the server\'s own page signs someone in', (tester) async {
    final browser = _Browser();
    FlutterWebAuth2Platform.instance = browser;
    await begin(tester);
    await findServer(tester);

    // Closing the page is not a problem to report.
    browser.answer = (_) => throw PlatformException(code: 'CANCELED');
    await tester.tap(find.text('Continue with GitLab'));
    await tester.pumpAndSettle();
    expect(find.text('Continue with GitLab'), findsOneWidget);
    expect(find.textContaining('did not'), findsNothing);

    // An answer to something this app did not ask is not taken.
    browser.answer = (_) =>
        'mattermost://localhost/login/desktop?client_token=x&server_token=handed';
    await tester.tap(find.text('Continue with GitLab'));
    await waitFor(tester, () => shows("The server didn't accept the browser sign-in. Try again."));
    expect(find.byType(Shell), findsNothing);

    browser.answer = (asked) {
      final token = asked.queryParameters['desktop_token'];
      return 'mattermost://localhost/login/desktop?client_token=$token&server_token=handed';
    };
    await tester.tap(find.text('Continue with GitLab'));
    await waitFor(tester, () => shows('Town Square'));
    core.dispose();
  });

  testWidgets('the sign-in screens fit large text', (tester) async {
    tester.view.physicalSize = const Size(320, 568);
    tester.view.devicePixelRatio = 1;
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearAllTestValues);
    await begin(tester);
    expect(tester.takeException(), isNull);
    await tester.enterText(find.byType(TextField), server.address);
    await tester.ensureVisible(find.text('Continue'));
    await tester.pump();
    await tester.tap(find.text('Continue'));
    await waitFor(tester, () => find.byType(SignInScreen).evaluate().isNotEmpty);
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
    await expectLater(tester, meetsGuideline(labeledTapTargetGuideline));
    expect(tester.takeException(), isNull);
    core.dispose();
  });
}

class _Folders(final String path) extends PathProviderPlatform with MockPlatformInterfaceMixin {
  @override
  Future<String?> getApplicationSupportPath() async => path;

  @override
  Future<String?> getApplicationCachePath() async => '$path/cache';
}

/// Stands in for the iPhone's side of notifications.
/// A red dot.
final _red = base64Decode(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR42mM4oaEBAALUARk7rVwIAAAAAElFTkSuQmCC',
);

/// What the phone keeps, which it does not say while it is [locked].
class _Keychain(final Map<String, String> _kept) extends MapBase<String, String> {
  bool locked = false;

  @override
  String? operator [](Object? key) => locked ? throw PlatformException(code: 'locked') : _kept[key];

  @override
  void operator []=(String key, String value) => _kept[key] = value;

  @override
  Iterable<String> get keys => _kept.keys;

  @override
  void clear() => _kept.clear();

  @override
  String? remove(Object? key) => _kept.remove(key);
}

/// The phone's photos, where someone picks [_red].
class _Photos(final String folder) extends ImagePickerPlatform {
  ImagePickerOptions? asked;

  @override
  Future<XFile?> getImageFromSource({
    required ImageSource source,
    ImagePickerOptions options = const ImagePickerOptions(),
  }) async {
    asked = options;
    return XFile((File('$folder/image_picker_1.png')..writeAsBytesSync(_red)).path);
  }
}

class _Phone {
  static const _channel = MethodChannel('matty/notifications');
  final calls = <MethodCall>[];
  final TestDefaultBinaryMessenger _messenger;
  Map<String, String>? _tapped;

  /// When the user allows notifications, if not at once.
  Completer<void>? allowed;

  _Phone(WidgetTester tester) : _messenger = tester.binding.defaultBinaryMessenger {
    _messenger.setMockMethodCallHandler(_channel, (call) async {
      calls.add(call);
      if (call.method == 'register') await allowed?.future;
      return switch (call.method) {
        'register' => {'token': 'c0ffee', 'sandbox': true},
        'tapped' => _tapped,
        _ => null,
      };
    });
  }

  /// What it was last asked to do with [method].
  Object? asked(String method) => calls.lastWhere((call) => call.method == method).arguments;

  Future<void> tap(Map<String, String> notification) async {
    _tapped = notification;
    final call = _channel.codec.encodeMethodCall(const MethodCall('tapped'));
    await _messenger.handlePlatformMessage(_channel.name, call, (_) {});
  }
}

/// Stands in for the phone's browser sheet.
class _Browser() extends FlutterWebAuth2Platform with MockPlatformInterfaceMixin {
  late String Function(Uri asked) answer;

  @override
  Future<String> authenticate({
    required String url,
    required String callbackUrlScheme,
    required Map<String, dynamic> options,
  }) async => answer(Uri.parse(url));
}

/// Stands in for the phone's browser.
class _Launcher(final ValueChanged<String> onOpen)
    extends UrlLauncherPlatform
    with MockPlatformInterfaceMixin {
  @override
  LinkDelegate? get linkDelegate => null;

  @override
  Future<bool> launchUrl(String url, LaunchOptions options) async {
    onOpen(url);
    return true;
  }
}
