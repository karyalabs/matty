import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:cupertino_ui/cupertino_ui.dart' show CupertinoDatePicker;
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';
import 'package:flutter_web_auth_2_platform_interface/flutter_web_auth_2_platform_interface.dart';
import 'package:image_picker_platform_interface/image_picker_platform_interface.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';
import 'package:matty/about.dart';
import 'package:matty/bookmarks.dart';
import 'package:matty/channels.dart';
import 'package:matty/commands.dart';
import 'package:matty/conversation.dart';
import 'package:matty/activity.dart';
import 'package:matty/core.dart';
import 'package:matty/files.dart';
import 'package:matty/home.dart';
import 'package:matty/integrations.dart';
import 'package:matty/later.dart';
import 'package:matty/links.dart';
import 'package:matty/parts.dart';
import 'package:matty/main.dart';
import 'package:matty/message.dart';
import 'package:matty/priority.dart';
import 'package:matty/sharing.dart';
import 'package:matty/sign_in.dart';
import 'package:matty/src/rust/api/actions.dart' as rust;
import 'package:matty/src/rust/api/rows.dart';
import 'package:matty/suggestions.dart';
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

    server
      ..picture('cyd', _red)
      ..noPictures = true;
    await findServer(tester);
    expect(find.text('Continue with GitLab'), findsOneWidget);
    await signIn(tester, 'ada', 'wrong');
    await waitFor(tester, () => shows('Wrong email, username or password.'));
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => find.byType(Shell).evaluate().isNotEmpty && shows('Town Square'));
    expect(find.byType(SignInScreen), findsNothing);

    // Closing the app and opening it again.
    await waitFor(tester, () => core.loaded);
    core.dispose();
    server.noPictures = false;
    await start(tester);
    await waitFor(tester, () => shows('Town Square'));
    // What was asked before the phone was connected is known this time too.
    await waitFor(tester, () => core.rights.invite && core.rights.manage);
    await waitFor(tester, () => core.avatars.containsKey('cyd'));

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
    expect(await const FlutterSecureStorage().read(key: 'accounts'), isNot(contains('secret')));

    // Nor does a session that makes no sense.
    core.dispose();
    FlutterSecureStorage.setMockInitialValues({
      'accounts': '{"open":"x","accounts":[{"account":"{}","team":"","expired":false}]}',
    });
    await start(tester);
    await waitFor(tester, () => find.byType(ServerScreen).evaluate().isNotEmpty);

    // Signing in again is remembered again.
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square'));
    core.dispose();
    await start(tester);
    await waitFor(tester, () => shows('Town Square'));
    core.dispose();
  }, variant: const TargetPlatformVariant({.iOS, .android}));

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
    await tester.enterText(find.byType(TextField), '@bea');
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
    String? path;
    unawaited(core.download(file.id, file.name).then((there) => path = there));
    await waitFor(tester, () => path != null);
    expect(File(path!).readAsStringSync(), 'Bring the plans.');
    core.dispose();
  });

  testWidgets('a draft from another device stays as it is there', (tester) async {
    await begin(tester);
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square') && core.loaded);
    Future<void> open() async {
      await tester.tap(find.text('Town Square'));
      await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);
      await tester.pump(const Duration(seconds: 1));
    }

    final box = find.descendant(of: find.byType(Composer), matching: find.byType(TextField));
    String written() => tester.widget<TextField>(box).controller!.text;
    String? kept() => core.draft('town', '')?.text;

    // It comes into a box nobody typed in, changes there, and goes.
    await open();
    server.draft('town', 'From the desk');
    await waitFor(tester, () => written() == 'From the desk');
    server.draft('town', 'From the desk again');
    await waitFor(tester, () => written() == 'From the desk again');
    server.draft('town', '');
    await waitFor(tester, () => written().isEmpty);

    // Leaving changes nothing, though the box has not shown the newest.
    server.draft('town', 'One');
    await waitFor(tester, () => kept() == 'One');
    await tester.pageBack();
    await tester.pumpAndSettle();
    expect(kept(), 'One');
    await open();
    server.draft('town', '', files: const []);
    await waitFor(tester, () => kept() == null);
    await tester.pageBack();
    await tester.pumpAndSettle();
    expect(kept(), isNull);

    // What was typed here stays, and is kept.
    await open();
    await tester.enterText(box, 'Typed here');
    server.draft('town', 'Meanwhile');
    await waitFor(tester, () => kept() == 'Meanwhile');
    expect(written(), 'Typed here');
    await tester.pageBack();
    await waitFor(tester, () => kept() == 'Typed here');
    await tester.pumpAndSettle();

    // Also when it was emptied.
    await open();
    await tester.enterText(box, '');
    await tester.pageBack();
    await waitFor(tester, () => kept() == null);
    core.dispose();
  });

  testWidgets('files of a draft go with the message, once', (tester) async {
    await begin(tester);
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square') && core.loaded);
    server.draft('town', 'With a file', files: const ['plans']);
    await waitFor(tester, () => core.draft('town', '')?.files.length == 1);
    expect(core.attached('town', ''), hasLength(1));

    // The draft has it until the phone hears that it is gone.
    expect(core.takeAttached('town', ''), ['plans']);
    expect(core.draft('town', '')?.files, hasLength(1));
    expect(core.attached('town', ''), isEmpty);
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
    core.dispose();
  });

  testWidgets('a message is sent later, changed, sent now and deleted', (tester) async {
    await begin(tester);
    server.schedules = true;
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square') && core.loaded);
    await tester.tap(find.text('Town Square'));
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);
    await tester.pumpAndSettle();
    final box = find.byType(TextField);
    String written() => tester.widget<TextField>(box).controller!.text;
    Future<void> later(String when) async {
      await tester.longPress(find.byTooltip('Send'));
      await tester.pumpAndSettle();
      await tester.tap(find.textContaining(when));
      // Not until all is still: Send turns while the server is asked.
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 400));
    }

    // There is nothing to send.
    await tester.longPress(find.byTooltip('Send'));
    await tester.pumpAndSettle();
    expect(shows('Send later'), isFalse);

    // A command runs now or not at all.
    await tester.enterText(box, '/away');
    await tester.pump();
    await tester.longPress(find.byTooltip('Send'));
    await tester.pumpAndSettle();
    expect(shows('Send later'), isFalse);
    expect(written(), '/away');

    // Android's back closes the sheet and nothing else.
    await tester.enterText(box, 'Refused');
    await tester.pump();
    await tester.longPress(find.byTooltip('Send'));
    await tester.pumpAndSettle();
    expect(shows('Send later'), isTrue);
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    expect(shows('Send later'), isFalse);
    expect(find.byType(Conversation), findsOneWidget);

    // What the server does not take stays.
    await tester.pump();
    await later('Tomorrow at');
    await waitFor(tester, () => shows('The server does not take this.'));
    expect(written(), 'Refused');
    expect(find.byIcon(LucideIcons.calendarClock), findsNothing);

    final notes = File('${folder.path}/notes.txt');
    await tester.runAsync(() => notes.writeAsString('Bring the plans.'));
    core.attach('town', '', path: notes.path, name: 'notes.txt');
    await waitFor(tester, () => core.attached('town', '').single.state is Transfer_Done);
    await tester.enterText(box, 'Good morning');
    await tester.pump();
    await later('Tomorrow at');
    await waitFor(tester, () => find.textContaining('Message scheduled').evaluate().isNotEmpty);
    await waitFor(tester, () => written().isEmpty);
    expect(find.byType(AttachedFiles), findsNothing);
    final now = DateTime.now();
    final tomorrow = DateTime(now.year, now.month, now.day + 1, 9);
    expect(server.scheduled.values.single, {
      ...server.scheduled.values.single,
      'channel_id': 'town',
      'root_id': '',
      'message': 'Good morning',
      'scheduled_at': tomorrow.millisecondsSinceEpoch,
      'file_ids': hasLength(1),
    });
    expect(find.textContaining('Message scheduled for tomorrow at 9:00'), findsOneWidget);
    await tester.enterText(box, 'And lunch');
    await tester.pump();
    await later('In 1 hour');
    // What is written before the server has answered stays.
    await tester.enterText(box, 'Dinner');
    await waitFor(tester, () => shows('2 scheduled messages in this channel.'));
    await waitFor(tester, () => find.byIcon(LucideIcons.arrowUp).evaluate().isNotEmpty);
    expect(written(), 'Dinner');
    await tester.enterText(box, '');

    await tester.tap(find.text('2 scheduled messages in this channel.'));
    await tester.pumpAndSettle();
    expect(shows('Scheduled (2)'), isTrue);
    await waitFor(tester, () => shows('notes.txt'));
    await tester.tap(find.text('Good morning'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Edit'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField).last, 'Refused');
    await tester.pump();
    await tester.tap(find.text('Save'));
    await waitFor(tester, () => shows('The server does not take this.'));
    expect(shows('Edit message'), isTrue);
    await tester.enterText(find.byType(TextField).last, 'Good morning, all');
    await tester.tap(find.text('Send'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Another time'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Done'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Save'));
    await waitFor(tester, () => shows('Good morning, all') && !shows('Edit message'));
    final changed = server.scheduled.values.first;
    expect(changed['message'], 'Good morning, all');
    expect(changed['scheduled_at'], tomorrow.millisecondsSinceEpoch);

    await tester.tap(find.text('Good morning, all'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Send now'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Send'));
    await waitFor(tester, () => shows('Scheduled (1)') && server.scheduled.length == 1);
    await waitFor(tester, () => core.channels['town']!.last.source == 'Good morning, all');

    await tester.tap(find.text('And lunch'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Delete'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Delete'));
    await waitFor(tester, () => server.scheduled.isEmpty && !shows('And lunch'));
    expect(find.textContaining('hold the send button'), findsOneWidget);
    await tester.pageBack();
    await tester.pumpAndSettle();
    expect(find.byIcon(LucideIcons.calendarClock), findsNothing);
    core.dispose();
  });

  testWidgets('the line about scheduled messages moves nothing that is read', (tester) async {
    await begin(tester);
    server.planAhead();
    final answer = Completer<void>();
    server.planned = answer.future;
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square'));
    await tester.tap(find.text('Town Square'));
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);
    await tester.pumpAndSettle();
    final line = find.byIcon(LucideIcons.calendarClock);
    Rect newest() => tester.getRect(find.byType(Message).first);
    final place = newest();
    answer.complete();
    await waitFor(tester, () => core.scheduled.length == 3);
    await tester.pumpAndSettle();
    expect(line, findsNothing);
    expect(newest(), place);

    // Writing brings the keyboard, which moves them as well.
    await tester.tap(find.byType(TextField));
    await tester.pumpAndSettle();
    expect(line, findsOneWidget);

    // One from another device, and then something new to read.
    final planned = core.scheduledIn('town', '').single.id;
    unawaited(rust.deleteScheduled(id: planned));
    await waitFor(tester, () => core.scheduledIn('town', '').isEmpty);
    await tester.pumpAndSettle();
    final free = newest();
    unawaited(
      rust.scheduleMessage(
        channelId: 'town',
        rootId: '',
        message: 'From the desktop',
        fileIds: const [],
        at: DateTime.now().add(const Duration(days: 1)).millisecondsSinceEpoch,
      ),
    );
    await waitFor(tester, () => core.scheduledIn('town', '').isNotEmpty);
    await tester.pumpAndSettle();
    expect(line, findsNothing);
    expect(newest(), free);
    server.say('bea', 'town', 'Who has the plans?');
    await waitFor(tester, () => line.evaluate().isNotEmpty);

    // It is there from the start the next time.
    await tester.pageBack();
    await tester.pumpAndSettle();
    await tester.tap(find.text('Town Square'));
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);
    expect(line, findsOneWidget);
    await tester.pumpAndSettle();

    // What is forwarded there goes now, and without the priority chosen for
    // the message being written.
    core.prioritize('town', const SendPriority(level: .urgent, ack: false));
    rust.forwardMessage(postId: core.channels['town']!.last.id, channelId: 'town', comment: 'Yes');
    await waitFor(tester, () => core.channels['town']!.last.source.startsWith('Yes'));
    expect(server.priority, isNull);
    expect(core.priorities, contains('town'));
    expect(core.scheduledIn('town', ''), hasLength(1));
    expect(line, findsOneWidget);
    core.dispose();
  });

  testWidgets('times to send at follow the clock the user chose', (tester) async {
    await begin(tester);
    server.planAhead();
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square') && core.scheduled.length == 3);
    await tester.tap(find.text('Town Square'));
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), 'Hello');
    for (final (military, nine) in [('false', '9:00 AM'), ('true', '09:00')]) {
      server.prefer('display_settings', 'use_military_time', military);
      await waitFor(tester, () => shows('Message scheduled for tomorrow at $nine.'));
      await tester.longPress(find.byTooltip('Send'));
      await tester.pumpAndSettle();
      expect(shows('Tomorrow at $nine'), isTrue);
      await tester.tap(find.text('Another time'));
      await tester.pumpAndSettle();
      final wheels = tester.widget<CupertinoDatePicker>(find.byType(CupertinoDatePicker));
      expect(wheels.use24hFormat, military == 'true');
      await tester.binding.handlePopRoute();
      await tester.pumpAndSettle();
    }
    await tester.tap(find.textContaining('Message scheduled'));
    await tester.pumpAndSettle();
    expect(shows('Send tomorrow at 09:00'), isTrue);
    expect(
      find.descendant(
        of: find.byType(PriorityTag),
        matching: find.text('Urgent · Acknowledgement requested'),
      ),
      findsOneWidget,
    );
    core.dispose();
  });

  testWidgets('scheduled messages say what is wrong, and fit large text', (tester) async {
    await begin(tester);
    server.planAhead();
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Drafts') && core.loaded && core.scheduled.length == 3);
    tester.view.physicalSize = const Size(320, 568);
    tester.view.devicePixelRatio = 1;
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearAllTestValues);
    final semantics = tester.ensureSemantics();
    await tester.pumpAndSettle();
    Future<void> fits() async {
      await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
      await expectLater(tester, meetsGuideline(labeledTapTargetGuideline));
      expect(tester.takeException(), isNull);
    }

    await tester.tap(find.text('Drafts'));
    await tester.pumpAndSettle();
    await tester.tapAt(tester.getCenter(find.text('Scheduled (3)')));
    await tester.pumpAndSettle();
    expect(shows("You don't have permission to post there."), isTrue);
    await fits();
    await tester.tap(find.text('Notes from the interview'));
    await tester.pumpAndSettle();
    await fits();
    await tester.tap(find.text('Edit'));
    await tester.pumpAndSettle();
    await _reveal(tester, 'Pick a time that is still ahead.');
    await fits();
    await tester.pageBack();
    await tester.pumpAndSettle();
    await tester.pageBack();
    await tester.pumpAndSettle();

    await _reveal(tester, 'Hiring');
    await tester.tap(find.text('Hiring'));
    await waitFor(tester, () => shows('A scheduled message was not sent.'));
    await tester.enterText(find.byType(TextField), 'Hello');
    await tester.pumpAndSettle();
    await fits();
    // As VoiceOver does it.
    expect(
      tester.getSemantics(find.byTooltip('Send')),
      isSemantics(
        tooltip: 'Send',
        isButton: true,
        isEnabled: true,
        hasTapAction: true,
        customActions: const [CustomSemanticsAction(label: 'Send later')],
      ),
    );
    semantics.dispose();
    core.dispose();
  });

  testWidgets('a message is marked as urgent', (tester) async {
    await begin(tester);
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square') && core.loaded);
    Future<void> openPriority() async {
      await tester.tap(find.byTooltip('Add to message'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Priority'));
      await tester.pumpAndSettle();
    }

    await tester.tap(find.text('Town Square'));
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);
    await openPriority();
    // Asking for an acknowledgement takes a license.
    expect(find.text('Request acknowledgement'), findsNothing);
    await tester.tap(find.text('Important'));
    await tester.tap(find.text('Done'));
    await tester.pumpAndSettle();
    expect(shows('Important'), isTrue);
    await tester.tap(find.byTooltip('Remove priority'));
    await tester.pumpAndSettle();
    expect(shows('Important'), isFalse);

    server.schedules = true;
    core.dispose();
    await start(tester);
    await waitFor(tester, () => shows('Town Square') && core.loaded);
    tester.view.physicalSize = const Size(320, 568);
    tester.view.devicePixelRatio = 1;
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearAllTestValues);
    await tester.pumpAndSettle();
    await _reveal(tester, 'Town Square');
    await tester.tap(find.text('Town Square'));
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);
    await openPriority();
    await tester.tap(find.text('Urgent'));
    await tester.pump();
    await _reveal(tester, 'Request acknowledgement');
    await tester.tap(find.byType(Switch));
    await _reveal(tester, 'Done');
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
    await tester.tap(find.text('Done'));
    await tester.pumpAndSettle();
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
    await expectLater(tester, meetsGuideline(labeledTapTargetGuideline));
    expect(tester.takeException(), isNull);

    // It is there after leaving, and not for the thread of a message.
    const words = 'Urgent · Acknowledgement requested';
    await tester.pageBack();
    await tester.pumpAndSettle();
    await tester.tap(find.text('Town Square'));
    await waitFor(tester, () => shows(words));
    await tester.enterText(find.byType(TextField), 'The site is down');
    await tester.pump();
    await tester.tap(find.byTooltip('Send'));
    await waitFor(tester, () => server.priority != null);
    expect(server.priority, {
      'priority': 'urgent',
      'requested_ack': true,
      'persistent_notifications': false,
    });
    expect(shows(words), isFalse);

    // The next one is not marked, and one sent later can be.
    await tester.enterText(find.byType(TextField), 'It is back');
    await tester.pump();
    await tester.tap(find.byTooltip('Send'));
    await waitFor(tester, () => server.priority == null);
    core.prioritize('town', const SendPriority(level: .important, ack: false));
    await tester.enterText(find.byType(TextField), 'All is well');
    await tester.pumpAndSettle();
    await tester.longPress(find.byTooltip('Send'));
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.textContaining('Tomorrow'));
    await tester.pumpAndSettle();
    await tester.tap(find.textContaining('Tomorrow'));
    await waitFor(tester, () => core.scheduled.length == 1);
    expect(core.scheduled.single.priority, const SendPriority(level: .important, ack: false));
    expect(core.priorities, isEmpty);

    unawaited(
      openConversation(
        tester.element(find.byType(Conversation)),
        core.scheduled.single.channel!,
        rootId: 'post1',
      ),
    );
    await waitFor(tester, () => shows('Thread'));
    await tester.tap(find.byTooltip('Add to message').last);
    await tester.pumpAndSettle();
    expect(shows('Files'), isTrue);
    expect(shows('Priority'), isFalse);
    core.dispose();
  });

  test('the times to send at are still ahead', () {
    List<String> offered(DateTime now) => [
      for (final (_, label) in sendTimes(now, (at) => '${at.hour}:${at.minute}')) label,
    ];
    // A Wednesday.
    expect(offered(DateTime(2026, 11, 4, 9, 2)), [
      'In 1 hour (10:5)',
      'Today at 13:0',
      'Today at 17:0',
      'Tomorrow at 9:0',
      'Monday at 9:0',
    ]);
    expect(offered(DateTime(2026, 11, 4, 16)), [
      'In 1 hour (17:0)',
      'Tomorrow at 9:0',
      'Monday at 9:0',
    ]);
    // On a Sunday, Monday is tomorrow.
    expect(offered(DateTime(2026, 11, 8, 18)), ['In 1 hour (19:0)', 'Tomorrow at 9:0']);
    final monday = sendTimes(DateTime(2026, 11, 9, 18), (_) => '').last;
    expect(monday, (DateTime(2026, 11, 16, 9), 'Next Monday at '));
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

  testWidgets('a status and a profile say that the server does not answer', (tester) async {
    await begin(tester);
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square') && core.loaded);
    await tester.tap(find.text('You'));
    await tester.pumpAndSettle();
    final silence = Completer<void>();
    server.changing = silence.future;

    Future<void> save() async {
      bool canSave() => tester.widget<BarButton>(find.byType(BarButton)).onPressed != null;
      await tester.tap(find.text('Save'));
      await tester.pump(const Duration(seconds: 29));
      expect(shows('The server did not answer. Try again.'), isFalse);
      expect(canSave(), isFalse);
      await tester.pump(const Duration(seconds: 2));
      await tester.pumpAndSettle();
      expect(shows('The server did not answer. Try again.'), isTrue);
      expect(canSave(), isTrue);
    }

    await tester.tap(find.text('Set a status'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), 'Reading');
    await tester.pump();
    await save();
    expect(find.widgetWithText(TextField, 'Reading'), findsOneWidget);
    await tester.pageBack();
    await tester.pumpAndSettle();
    ScaffoldMessenger.of(tester.element(find.text('Edit profile'))).removeCurrentSnackBar();
    await tester.pumpAndSettle();

    await tester.tap(find.text('Edit profile'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField).at(2), 'Countess');
    await save();
    expect(find.widgetWithText(TextField, 'Countess'), findsOneWidget);
    silence.complete();
    core.dispose();
  });

  testWidgets('the licenses of the Rust parts are listed', (tester) async {
    final entries = await tester.runAsync(() => rustLicenses().toList());
    final crates = {for (final entry in entries!) ...entry.packages};
    expect(crates, containsAll(['Matty', 'tokio', 'rustls', 'flutter_rust_bridge']));
    expect(entries.every((entry) => entry.paragraphs.isNotEmpty), isTrue);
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

    // A pinned one stays when the others are cleared, and the next time.
    await search('icons');
    await search('');
    await tester.tap(find.byTooltip('Pin “lunch”'));
    await tester.pumpAndSettle();
    expect(shows('Pinned searches'), isTrue);
    await tester.tap(find.text('Clear'));
    await tester.pumpAndSettle();
    expect(shows('icons'), isFalse);
    core.dispose();
    await start(tester);
    await waitFor(tester, () => shows('Town Square') && core.loaded);
    await search('lunch');
    await search('');
    expect(shows('Recent searches'), isFalse);
    await tester.tap(find.byTooltip('Unpin “lunch”'));
    await tester.pumpAndSettle();
    expect(shows('Pinned searches'), isFalse);
    expect(shows('Recent searches'), isTrue);
    await tester.tap(find.text('Clear'));
    await tester.pumpAndSettle();
    expect(shows('lunch'), isFalse);
    core.dispose();
  });

  testWidgets('a search is finished with names and narrowed', (tester) async {
    await begin(tester);
    server
      ..hasLab = true
      ..say('bea', 'design', 'Icons are at https://example.com/icons')
      ..say('cyd', 'town', 'New icons at last');
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square') && core.loaded);
    await tester.tap(find.byType(TextField));
    await tester.testTextInput.receiveAction(.search);
    await tester.pumpAndSettle();
    final box = find.byType(TextField);
    String written() => tester.widget<TextField>(box).controller!.text;
    Finder tiles() => find.byType(ActivityTile);

    // People and days are offered while they are typed.
    await tester.enterText(box, 'icons');
    await tester.tap(find.text('from:ada'));
    await waitFor(tester, () => shows('Bea Ortiz'));
    expect(written(), 'icons from:');
    expect(find.byType(SuggestionRow), findsWidgets);
    expect(shows('@bea'), isTrue);
    await tester.tap(find.text('Bea Ortiz'));
    await tester.pumpAndSettle();
    expect(written(), 'icons from:bea ');
    await tester.testTextInput.receiveAction(.search);
    await waitFor(tester, () => tiles().evaluate().length == 2);
    await tester.enterText(box, 'icons on:yes');
    await tester.pump();
    expect(shows('Yesterday'), isTrue);

    await tester.enterText(box, 'icons');
    await tester.testTextInput.receiveAction(.search);
    await waitFor(tester, () => tiles().evaluate().length == 3);
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
    await tester.tap(find.text('All channels'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Design (2)'));
    await tester.pumpAndSettle();
    expect(tiles(), findsNWidgets(2));
    await tester.tap(find.text('Filters'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('With links'));
    await tester.pumpAndSettle();
    await tester.tapAt(const Offset(200, 20));
    await tester.pumpAndSettle();
    expect(tiles(), findsOneWidget);
    expect(shows('Filters (1)'), isTrue);

    // Days go in the search itself.
    await tester.tap(find.text('Any time'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Today'));
    await waitFor(tester, () => core.found?.terms.startsWith('icons on:') ?? false);
    expect(tiles(), findsOneWidget);
    await tester.pumpAndSettle();
    expect(written(), startsWith('icons on:'));
    await tester.tap(find.text('This team'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('All teams'));
    await waitFor(tester, () => server.everywhere == 1);

    // It fits a small phone with large text.
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearAllTestValues);
    tester.view
      ..physicalSize = const Size(320, 568)
      ..devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpAndSettle();
    // The ways to narrow stay in one row, Filters where it always shows.
    final tops = {
      for (final e in find.byType(Narrow).evaluate()) tester.getTopLeft(find.byWidget(e.widget)).dy,
    };
    expect(tops, hasLength(1));
    expect(find.text('Filters (1)').hitTestable(), findsOneWidget);
    await tester.ensureVisible(find.text('All channels'));
    await tester.pumpAndSettle();
    expect(find.text('All channels').hitTestable(), findsOneWidget);
    await tester.ensureVisible(find.text('Filters (1)'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Filters (1)'));
    await tester.pumpAndSettle();
    expect(shows('Filters'), isTrue, reason: 'the sheet has a title');
    expect(tester.takeException(), isNull);
    core.dispose();
  });

  testWidgets('what was found stays when the next page fails', (tester) async {
    await begin(tester);
    server
      ..mentionOften(70)
      ..refusesOlder = true;
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square') && core.loaded);
    await tester.tap(find.byType(TextField));
    await tester.testTextInput.receiveAction(.search);
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), 'question');
    await tester.testTextInput.receiveAction(.search);
    await waitFor(tester, () => core.found?.rows.length == 60);
    final more = find.byType(MoreRow);
    await tester.scrollUntilVisible(
      more,
      500,
      maxScrolls: 200,
      scrollable: find
          .descendant(of: find.byType(ListView), matching: find.byType(Scrollable))
          .last,
    );
    await waitFor(tester, () => shows('Couldn’t load more. Try again'));
    expect(core.found!.rows, hasLength(60));
    expect(find.byType(ActivityTile), findsWidgets);
    server.refusesOlder = false;
    await tester.tap(find.text('Couldn’t load more. Try again'));
    await waitFor(tester, () => core.found!.rows.length == 70);
    expect(more, findsNothing);
    core.dispose();
  });

  testWidgets('bots and priorities are marked in what is found, and in older mentions', (
    tester,
  ) async {
    await begin(tester);
    server
      ..schedules = true
      ..mentionOften(65)
      ..say(
        'ada',
        'design',
        'The disk was full, @ada.',
        at: DateTime(2026, 1, 5),
        props: {'from_webhook': 'true', 'override_username': 'Alerts'},
        metadata: {
          'priority': {'priority': 'urgent', 'requested_ack': true},
        },
      )
      ..say('helper', 'design', 'The disk is checked at noon.')
      ..say('bea', 'design', 'Which disk is it?');
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Design') && core.loaded && core.mentionsFrom != null);
    Finder tags() => find.descendant(of: find.byType(ActivityTile), matching: find.byType(BotTag));

    await tester.tap(find.text('Activity'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Mentions'));
    await tester.pumpAndSettle();
    expect(tags(), findsNothing);
    final hooked = find.textContaining('Alerts mentioned you', findRichText: true);
    await tester.scrollUntilVisible(find.byType(MoreRow), 500, maxScrolls: 200);
    await waitFor(tester, () => core.mentionsFrom == null);
    await tester.scrollUntilVisible(hooked, 500, maxScrolls: 200);
    await tester.pumpAndSettle();
    const urgent = 'Urgent · Acknowledgement requested';
    expect(shows(urgent), isTrue);
    expect(tags(), findsOneWidget);

    // A webhook counts as a bot, also one the user made.
    await tester.tap(find.text('Home'));
    await tester.pumpAndSettle();
    await tester.tap(find.byType(TextField));
    await tester.testTextInput.receiveAction(.search);
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), 'disk');
    await tester.testTextInput.receiveAction(.search);
    await waitFor(tester, () => find.byType(ActivityTile).evaluate().length == 3);
    expect(tags(), findsNWidgets(2));
    expect(find.text(urgent), findsOneWidget);
    await tester.tap(find.text('Filters'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Written by people'));
    await tester.pumpAndSettle();
    await tester.tapAt(const Offset(200, 20));
    await tester.pumpAndSettle();
    expect(find.byType(ActivityTile), findsOneWidget);
    expect(find.textContaining('Which disk is it?', findRichText: true), findsOneWidget);
    expect(tags(), findsNothing);
    core.dispose();
  });

  testWidgets('a channel is searched from its details', (tester) async {
    await begin(tester);
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Design') && core.loaded);
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Channel details'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Search messages and files'));
    await tester.pumpAndSettle();
    final box = tester.widget<TextField>(find.byType(TextField));
    expect(box.controller!.text, 'in:design ');
    expect(core.found, isNull);
    await tester.enterText(find.byType(TextField), 'in:design new');
    await tester.testTextInput.receiveAction(.search);
    await waitFor(tester, () => find.byType(ActivityTile).evaluate().length == 1);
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

  testWidgets('older mentions load at the end of the list, in order with threads', (tester) async {
    await begin(tester);
    server
      ..mentionOften(70)
      ..follows = 40
      ..refusesOlder = true;
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => core.mentionsFrom != null && core.olderThreads);
    await tester.tap(find.text('Activity'));
    await tester.pumpAndSettle();
    final early = core.olderThreadsFailed || core.olderMentionsFailed;
    expect(early, isFalse, reason: 'nobody has scrolled to the end');
    // The threads there are end sooner than the mentions.
    final list = find.byType(ActivityList);
    int rows() => tester.widget<ActivityList>(list).rows.length;
    expect(rows(), 50);
    await tester.tap(find.text('Mentions'));
    await tester.pumpAndSettle();
    expect(rows(), 60);
    await tester.scrollUntilVisible(find.byType(MoreRow), 500, maxScrolls: 200);
    await waitFor(tester, () => shows('Couldn’t load more. Try again'));
    server.refusesOlder = false;
    await tester.tap(find.text('Couldn’t load more. Try again'));
    await waitFor(tester, () => core.mentionsFrom == null);
    expect(rows(), 70);
    await tester.pumpAndSettle();
    expect(find.byType(MoreRow), findsNothing);

    await tester.tap(find.text('All'));
    await tester.pumpAndSettle();
    expect(rows(), 50);
    await tester.scrollUntilVisible(find.byType(MoreRow), 500, maxScrolls: 200);
    await waitFor(tester, () => core.allFrom == null);
    expect(rows(), 110);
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
    expect(find.widgetWithText(SheetAction, firstHost), findsOneWidget);
    expect(
      find.descendant(
        of: find.widgetWithText(SheetAction, firstHost),
        matching: find.byType(MentionBadge),
      ),
      findsOneWidget,
    );
    await tester.tapAt(const Offset(20, 20));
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

  testWidgets('user groups are opened, made, changed and archived', (tester) async {
    await begin(tester);
    server
      ..groups = ['developers', 'sales']
      ..say('cyd', 'design', 'Lunch for @developers is here.');
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Design') && core.loaded && core.groups != null);

    // Its mention leads to who is in it.
    await tester.tap(find.text('Design'));
    await waitFor(
      tester,
      () => find.textContaining('Lunch for', findRichText: true).evaluate().isNotEmpty,
    );
    await tester.pumpAndSettle();
    await tester.tapOnText(find.textRange.ofSubstring('@developers'));
    await waitFor(tester, () => shows('Bea Ortiz') && shows('@developers'));
    await tester.pumpAndSettle();
    await tester.pageBack();
    await tester.pumpAndSettle();
    await tester.pageBack();
    await tester.pumpAndSettle();

    await tester.tap(find.text('Example'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('User groups'));
    await tester.pumpAndSettle();
    expect(shows('sales'), isTrue);
    await tester.tap(find.text('Mine'));
    await tester.pumpAndSettle();
    expect(shows('sales'), isFalse);
    await tester.tap(find.text('All'));
    await tester.pumpAndSettle();

    // Its mention follows its name, and has to be free.
    await tester.tap(find.text('Create'));
    await waitFor(tester, () => shows('Cyd Moreau'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField).first, 'Sales');
    await tester.pump();
    await tester.tap(find.text('Create'));
    await tester.pump();
    expect(shows('@sales is already taken.'), isTrue);
    expect(shows('Pick at least one person.'), isTrue);
    await tester.enterText(find.byType(TextField).first, 'Book club');
    await tester.pump();
    expect(shows('book-club'), isTrue);
    expect(shows('Ada Lovelace'), isTrue);
    await _reveal(tester, 'Cyd Moreau');
    await tester.tap(find.text('Cyd Moreau'));
    await tester.pump();
    await tester.tap(find.text('Create'));
    await tester.pumpAndSettle();
    await waitFor(tester, () => shows('@book-club'));

    await tester.tap(find.text('Book club'));
    await waitFor(tester, () => shows('Cyd Moreau'));
    await tester.pumpAndSettle();
    Future<void> choose(String action) async {
      await tester.tap(find.byTooltip('Group options'));
      await tester.pumpAndSettle();
      await tester.tap(find.text(action));
      await tester.pumpAndSettle();
    }

    await choose('Join group');
    await waitFor(tester, () => shows('Ada Lovelace'));
    await choose('Edit group');
    await waitFor(tester, () => core.people.isNotEmpty);
    await tester.enterText(find.byType(TextField).first, 'Readers');
    await _reveal(tester, 'Cyd Moreau');
    await tester.tap(find.text('Cyd Moreau'));
    await tester.pump();
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    await waitFor(tester, () => shows('Readers') && !shows('Cyd Moreau'));
    expect(server.userGroups['group2']!.$2, {'ada'});
    expect(shows('@book-club'), isTrue);

    await choose('Archive group');
    await tester.tap(find.text('Archive'));
    await tester.pumpAndSettle();
    await waitFor(tester, () => shows('Archived') && !shows('Readers'));
    await tester.tap(find.text('Archived'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Readers'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Restore').last);
    await tester.pumpAndSettle();
    await waitFor(tester, () => !shows('Archived') && shows('Readers'));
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
    // It is not on the server, so its name takes its place.
    await waitFor(tester, () => shows('Floor plan'));
    await tester.tap(find.byType(AttachedImage).first);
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

  testWidgets('integrations post under names and pictures of their own', (tester) async {
    await begin(tester);
    tester.view.physicalSize = const Size(800, 1400);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Design') && core.loaded);
    server.integrate();
    await tester.tap(find.text('Activity'));
    // Whoever chooses a name is marked wherever it shows.
    Finder marked(String text) => find.descendant(
      of: find.ancestor(
        of: find.textContaining(text, findRichText: true),
        matching: find.byType(InkWell),
      ),
      matching: find.byType(BotTag),
    );
    await waitFor(tester, () => marked('Alerts mentioned you in Design').evaluate().isNotEmpty);
    await tester.tap(find.text('Messages'));
    await waitFor(tester, () => marked('Reports: Your report is ready.').evaluate().isNotEmpty);
    await tester.tap(find.text('Home'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => shows('Builds') && shows('Helper'));
    final posts = core.channels['design']!.reversed.take(7).toList().reversed;
    expect(
      [for (final post in posts) (post.author, post.bot, post.continues)],
      [
        ('Builds', true, false),
        ('Alerts', true, false),
        // It chose no name, and is no person either.
        ('Cyd Moreau', true, false),
        ('Ada Lovelace', false, false),
        ('Helper', true, false),
        // An AI agent's words do not pass for hers.
        ('Ada Lovelace', false, false),
        ('Ada Lovelace', false, false),
      ],
    );
    expect(find.text('AI-generated, posted by @helper'), findsOneWidget);
    Finder message(String author) =>
        find.ancestor(of: find.text(author), matching: find.byType(Message)).last;
    Finder within(String author, Finder what) =>
        find.descendant(of: message(author), matching: what);
    await waitFor(tester, () => within('Builds', find.byType(Image)).evaluate().isNotEmpty);
    expect(within('Alerts', find.byIcon(LucideIcons.webhook)), findsOneWidget);
    // The last is on the quote of what Alerts said.
    expect(find.byType(BotTag), findsNWidgets(5));
    expect(find.descendant(of: find.byType(LinkPreview), matching: find.byType(BotTag)), findsOne);
    // Nothing on the phone's own network is asked for a picture.
    await waitFor(tester, () => core.noImage.any((url) => url.contains('127.0.0.1')));
    expect(server.iconsAsked, 1);
    final backup = find.ancestor(
      of: find.textContaining('The backup is done.', findRichText: true),
      matching: find.byType(Message),
    );
    expect(find.descendant(of: backup, matching: find.byIcon(LucideIcons.webhook)), findsOneWidget);

    // They say who made them, and lead no further.
    await tester.tap(find.text('Builds'));
    await tester.pumpAndSettle();
    expect(find.text('An integration made by @ada posted this.'), findsOneWidget);
    await tester.tapAt(const Offset(10, 10));
    await tester.pumpAndSettle();
    await tester.longPress(message('Alerts'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Save message'));
    await tester.pumpAndSettle();
    await tester.longPress(message('Alerts'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('About this integration'));
    await tester.pumpAndSettle();
    expect(find.text('An integration made by @ada posted this.'), findsOneWidget);
    await tester.tapAt(const Offset(10, 10));
    await tester.pumpAndSettle();
    await tester.pageBack();
    await tester.pumpAndSettle();

    // Also away from their channel.
    await tester.tap(find.text('Saved'));
    await waitFor(tester, () => marked('Alerts in Design').evaluate().isNotEmpty);

    tester.view.physicalSize = const Size(320, 568);
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearAllTestValues);
    await tester.pumpAndSettle();
    await tester.tap(find.byType(ActivityTile));
    await waitFor(tester, () => find.byType(BotTag).evaluate().isNotEmpty);
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
    await expectLater(tester, meetsGuideline(labeledTapTargetGuideline));
    core.dispose();
  });

  testWidgets('an automatic reply is a message that nobody edits', (tester) async {
    await begin(tester);
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Design') && core.loaded);
    const away = 'system_auto_responder';
    server
      ..say('bea', 'design', 'I am away until Monday.', type: away)
      ..say('bea', 'design', 'Now I am here.')
      ..say('ada', 'design', 'Back at two.', type: away)
      ..say('ada', 'design', 'Hello again.');
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => shows('Hello again.'));
    final posts = core.channels['design']!;
    expect(
      [
        for (final post in posts.sublist(posts.length - 4))
          (post.author, post.autoReply, post.system, post.continues, post.canEdit),
      ],
      [
        ('Bea Ortiz', true, false, false, false),
        ('Bea Ortiz', false, false, false, false),
        ('Ada Lovelace', true, false, false, false),
        ('Ada Lovelace', false, false, false, true),
      ],
    );
    expect(find.text('AUTOMATIC REPLY'), findsNWidgets(2));
    expect(find.bySemanticsLabel(RegExp('Automatic reply')), findsWidgets);

    await tester.longPress(find.text('Back at two.', findRichText: true));
    await tester.pumpAndSettle();
    expect(shows('Copy text'), isTrue);
    expect(shows('Edit message'), isFalse);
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

  testWidgets('people, channels and emoji are suggested while typing', (tester) async {
    final semantics = tester.ensureSemantics();
    await begin(tester);
    server.without('design', 'cyd');
    server.groups = ['crew'];
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Design') && core.loaded);
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);
    await tester.pumpAndSettle();
    final box = find.descendant(of: find.byType(Composer), matching: find.byType(TextField));
    TextEditingValue value() => tester.widget<TextField>(box).controller!.value;
    final list = find.byType(SuggestionList);
    List<String> values() => [
      if (list.evaluate().isNotEmpty)
        for (final row in tester.widget<SuggestionList>(list).rows) row.value,
    ];
    Finder row(String text) => find.descendant(of: list, matching: find.text(text));
    void type(String before, [String after = '']) => tester.testTextInput.updateEditingValue(
      TextEditingValue(
        text: '$before$after',
        selection: .collapsed(offset: before.length),
      ),
    );

    // Those in the channel first, then those who are not, then everyone.
    await tester.tap(box);
    await tester.pump();
    final field = tester.getRect(box);
    type('Hi @', 'and all');
    await waitFor(tester, () => values().contains('@cyd'));
    type('Hi ', 'and all');
    type('Hi @', 'and all');
    await tester.pump();
    expect(values(), ['@bea', '@cyd', '@helper', '@crew', '@here', '@channel', '@all']);
    expect(row('Bea Ortiz'), findsOneWidget);
    expect(row('@bea'), findsOneWidget);
    expect(row('Not in this channel · @cyd'), findsOneWidget);
    expect(tester.getRect(list).height, lessThan(5 * 52 + 2));
    expect(tester.getRect(box), field);
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
    await expectLater(tester, meetsGuideline(labeledTapTargetGuideline));

    // It takes the place of the word at the cursor, and the keyboard stays.
    await tester.tap(row('Bea Ortiz'));
    await tester.pump();
    expect(value().text, 'Hi @bea and all');
    expect(value().selection.baseOffset, 'Hi @bea '.length);
    expect(tester.testTextInput.isVisible, isTrue);
    expect(list, findsNothing);

    // What the server adds late moves nothing.
    final looked = Completer<void>();
    server.looking = looked.future;
    type('@b');
    await waitFor(tester, () => row('Bea Ortiz').evaluate().isNotEmpty);
    type('@c');
    await waitFor(tester, () => values().contains('@crew'));
    final crew = tester.getRect(row('@crew'));
    looked.complete();
    server.looking = null;
    await waitFor(tester, () => values().contains('@cyd'));
    expect(tester.getRect(row('@crew')), crew);

    // Channels, and those of the team the user is not in.
    type('See ~');
    await waitFor(tester, () => values().contains('~lunch'));
    expect(row('Not joined · ~lunch'), findsOneWidget);
    type('See ~des');
    await tester.pump();
    expect(values(), ['~design']);
    await tester.tap(row('Design'));
    await tester.pump();
    expect(value().text, 'See ~design ');

    // Emoji go in as what they are.
    type(':t');
    await tester.pump();
    expect(list, findsNothing);
    type(':tad');
    await tester.pump();
    expect(values().first, '🎉');
    await tester.tap(row(':tada:'));
    await tester.pump();
    expect(value().text, '🎉 ');

    // Not in code, in an address, or once the user leaves the box.
    for (final text in ['`x @b', 'mail ada@b', '@b ']) {
      type(text);
      await tester.pump();
      expect(list, findsNothing, reason: text);
    }
    type('@b');
    await waitFor(tester, () => list.evaluate().isNotEmpty);
    FocusManager.instance.primaryFocus!.unfocus();
    await tester.pump();
    await tester.pump();
    expect(list, findsNothing);
    semantics.dispose();
    core.dispose();
  });

  testWidgets('suggestions come in replies and edits, and large text fits', (tester) async {
    await begin(tester);
    server
      ..denied.add('use_channel_mentions')
      ..say('ada', 'town', 'My words', root: 'post0');
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square') && core.loaded);
    await tester.tap(find.text('Town Square'));
    await waitFor(tester, () => shows('1 reply'));
    await tester.tap(find.text('1 reply'));
    await waitFor(tester, () => shows('Thread'));
    await tester.pumpAndSettle();
    final box = find.byType(TextField).last;
    final list = find.byType(SuggestionList);
    Finder row(String text) => find.descendant(of: list, matching: find.text(text));
    await tester.enterText(box, 'ok @be');
    await waitFor(tester, () => row('Bea Ortiz').evaluate().isNotEmpty);
    await tester.tap(row('Bea Ortiz'));
    await tester.pump();
    expect(tester.widget<TextField>(box).controller!.text, 'ok @bea ');

    // The list goes with the box it is for.
    await tester.enterText(box, 'ok @be');
    await waitFor(tester, () => list.evaluate().isNotEmpty);
    await tester.longPress(find.textContaining('My words', findRichText: true).last);
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('Edit message'));
    await tester.tap(find.text('Edit message'));
    await tester.pumpAndSettle();
    expect(list, findsNothing);
    await tester.enterText(find.byType(TextField).last, 'My @cy');
    await waitFor(tester, () => row('Cyd Moreau').evaluate().isNotEmpty);
    await tester.tap(row('Cyd Moreau'));
    await tester.pump();
    await tester.tap(find.byTooltip('Save'));
    await waitFor(tester, () => find.byTooltip('Save').evaluate().isEmpty);
    await waitFor(
      tester,
      () => find.textContaining('My @cyd', findRichText: true).evaluate().isNotEmpty,
    );

    tester.view.physicalSize = const Size(320, 568);
    tester.view.devicePixelRatio = 1;
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearAllTestValues);
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField).last, '@');
    await waitFor(tester, () => list.evaluate().isNotEmpty);
    // It would notify no one here.
    final rows = tester.widget<SuggestionList>(list).rows;
    expect(rows.map((row) => row.value), isNot(contains('@here')));
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
    expect(tester.takeException(), isNull);
    core.dispose();
  });

  testWidgets('a message to many asks first, and whom it missed can be added', (tester) async {
    await begin(tester);
    server
      ..asksFirst = true
      ..crowd = 40
      ..without('design', 'cyd');
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Design') && core.loaded);
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => shows('42 members'));
    final box = find.descendant(of: find.byType(Composer), matching: find.byType(TextField));
    String written() => tester.widget<TextField>(box).controller!.text;
    await tester.enterText(box, 'Lunch, @channel!');
    await tester.pump();
    await tester.tap(find.byTooltip('Send'));
    await tester.pumpAndSettle();
    expect(find.text('Notify everyone in this channel?'), findsOneWidget);
    expect(find.text('@all, @channel and @here notify all 42 members.'), findsOneWidget);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(written(), 'Lunch, @channel!');
    await tester.tap(find.byTooltip('Send'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Send'));
    await tester.pumpAndSettle();
    expect(written(), isEmpty);
    await waitFor(
      tester,
      () => find.textContaining('Lunch, ', findRichText: true).evaluate().isNotEmpty,
    );

    // In code it mentions no one.
    await tester.enterText(box, 'Say `@channel`');
    await tester.pump();
    await tester.tap(find.byTooltip('Send'));
    await tester.pump();
    expect(written(), isEmpty);

    server.missed('design', 'cyd');
    await waitFor(tester, () => shows('Only visible to you'));
    await tester.tap(find.text('Add'));
    await waitFor(tester, () => shows('43 members'));
    expect(shows('Only visible to you'), isFalse);
    core.dispose();
  });

  testWidgets('a message to many asks before it is sent later, and all fits', (tester) async {
    await begin(tester);
    server
      ..planAhead()
      ..asksFirst = true
      ..crowd = 40;
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square') && core.scheduled.length == 3);
    await tester.tap(find.text('Town Square'));
    await waitFor(tester, () => shows('43 members'));
    await tester.pumpAndSettle();
    final box = find.descendant(of: find.byType(Composer), matching: find.byType(TextField));
    String written() => tester.widget<TextField>(box).controller!.text;
    Future<void> later() async {
      await tester.longPress(find.byTooltip('Send'));
      await tester.pumpAndSettle();
      await tester.tap(find.textContaining('Tomorrow at'));
      await tester.pumpAndSettle();
      expect(find.text('Notify everyone in this channel?'), findsOneWidget);
    }

    const urgent = SendPriority(level: .urgent, ack: false);
    core.prioritize('town', urgent);
    await tester.enterText(box, 'Lunch, @channel!');
    await tester.pump();
    for (final ask in [
      later,
      () async {
        await tester.tap(find.byTooltip('Send'));
        await tester.pumpAndSettle();
      },
    ]) {
      await ask();
      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();
      expect(written(), 'Lunch, @channel!');
      expect(shows('Urgent'), isTrue);
      expect(core.priorities['town'], urgent);
    }
    expect(server.scheduled, hasLength(3));
    await later();
    await tester.tap(find.text('Send'));
    await waitFor(tester, () => core.scheduledIn('town', '').length == 2 && written().isEmpty);
    expect(core.priorities, isEmpty);
    expect(server.scheduled.values.last['metadata'], {
      'priority': containsPair('priority', 'urgent'),
    });

    // The suggestions, the line, the priority and the box, over the keyboard of
    // a small phone with large text.
    core.prioritize('town', const SendPriority(level: .urgent, ack: true));
    tester.view.physicalSize = const Size(320, 568);
    tester.view.devicePixelRatio = 1;
    tester.view.viewInsets = const FakeViewPadding(bottom: 253);
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearAllTestValues);
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
    final list = find.byType(SuggestionList);
    final line = tester.getRect(find.byType(ScheduledLine));
    final tag = tester.getRect(find.byType(ChosenPriority));
    await tester.enterText(box, '@');
    await waitFor(tester, () => list.evaluate().isNotEmpty);
    await tester.pumpAndSettle();
    // The list covers the line, and moves nothing.
    expect(tester.getRect(find.byType(ScheduledLine)), line);
    expect(tester.getRect(find.byType(ChosenPriority)), tag);
    expect(tester.getRect(list).bottom, lessThanOrEqualTo(tag.top));
    expect(tester.getRect(list).height, greaterThan(12 + 2 * 40));
    expect(tester.getRect(box).bottom, lessThanOrEqualTo(568 - 253));
    expect(tester.takeException(), isNull);
    await tester.tap(find.descendant(of: list, matching: find.text('Bea Ortiz')));
    await tester.pumpAndSettle();
    expect(written(), '@bea ');
    expect(list, findsNothing);
    core.dispose();
  });

  testWidgets('notifications come here, lead to their message and stop', (tester) async {
    debugDefaultTargetPlatformOverride = .iOS;
    final phone = _Phone(tester);
    await begin(tester);
    server.notifies = true;
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => server.phone != null && core.loaded);
    final key = core.accounts.open!;
    expect(server.phone, {'token': 'c0ffee', 'sandbox': true, 'account': key});
    expect(phone.asked('badge'), {'count': core.waiting});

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
    expect(phone.calls.map((call) => call.method), isNot(contains('register')));
    core.dispose();
    debugDefaultTargetPlatformOverride = null;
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
    await waitFor(tester, () => core.people.isNotEmpty || shows('Design'));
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

  testWidgets('words are marked in one channel, also the next time', (tester) async {
    await begin(tester);
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square') && core.loaded);
    bool marked(String channel, String word) => [
      for (final post in core.channels[channel] ?? const <PostRow>[])
        for (final block in post.blocks)
          if (block case RichBlock_Paragraph(:final spans)) ...spans,
    ].any((span) => span.mentionsMe && span.text == word);

    await tester.tap(find.text('Town Square'));
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);
    await tester.tap(find.byTooltip('Channel details'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Notifications'));
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('Words to highlight here'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Words to highlight here'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), 'lunch, workspace');
    await tester.tap(find.byTooltip('Add word'));
    await waitFor(tester, () => shows('lunch') && shows('workspace'));
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
    expect(marked('town', 'Lunch'), isTrue);
    await tester.tap(find.byTooltip('Remove workspace'));
    await waitFor(tester, () => !shows('workspace'));
    core.dispose();

    await start(tester);
    await waitFor(tester, () => shows('Town Square') && core.loaded);
    await tester.tap(find.text('Town Square'));
    await waitFor(tester, () => marked('town', 'Lunch'));
    expect(marked('town', 'workspace'), isFalse);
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

  testWidgets('what other apps share goes in the box of a conversation', (tester) async {
    final share = _ShareSheet(tester);
    await begin(tester);
    final notes = File('${folder.path}/notes.txt');
    await tester.runAsync(() => notes.writeAsString('Bring the plans.'));
    Map<String, Object> file(String name, int size, {bool copied = true}) => {
      'name': name,
      'size': size,
      if (copied) 'path': notes.path,
    };

    // Nobody is signed in yet, so it waits for that.
    await share.put({
      'text': 'Look at this',
      'files': [file('notes.txt', 16)],
      'unread': 0,
    });
    await waitFor(tester, () => shows('Sign in, and then pick where this goes.'));
    expect(find.byType(ShareScreen), findsNothing);
    await tester.pumpAndSettle(const Duration(seconds: 5));
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Share to') && core.loaded);
    expect(find.byType(SignInScreen), findsNothing);
    expect(share.limits, {'count': 10, 'size': 50 * 1024 * 1024});
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
    await expectLater(tester, meetsGuideline(labeledTapTargetGuideline));

    final box = find.descendant(of: find.byType(Composer), matching: find.byType(TextField));
    String written() => tester.widget<TextField>(box).controller!.text;
    final sent = server.last;
    await tester.tap(find.text('Town Square'));
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);
    expect(written(), 'Look at this');
    expect(shows('notes.txt'), isTrue);
    expect(server.last, sent);

    // The next one is added to what is there. What does not fit stays out.
    await tester.enterText(box, 'Look at these');
    await share.put({
      'text': 'https://example.com/plans',
      'files': [file('film.mov', 60 * 1024 * 1024, copied: false), file('1000004711.jpg', 16)],
      'unread': 1,
    });
    await waitFor(tester, () => shows('Share to'));
    await tester.tap(find.text('Town Square'));
    await waitFor(
      tester,
      () => find.byType(Conversation).evaluate().length == 1 && !shows('Share to'),
    );
    expect(written(), 'Look at these\nhttps://example.com/plans');
    expect(core.attached('town', '').map((file) => file.name), ['notes.txt', 'Photo.jpg']);
    expect(
      find.text(
        'film.mov is 60 MB. Files must be under 50 MB. '
        'Your phone could not read one of the files.',
      ),
      findsOneWidget,
    );
    await tester.pump(const Duration(seconds: 5));
    await tester.pumpAndSettle();

    // Someone the user has not written with yet.
    await tester.pageBack();
    await tester.pumpAndSettle();
    await share.put({'text': 'For you', 'files': <Object>[], 'unread': 0});
    await waitFor(tester, () => shows('Share to') && core.people.isNotEmpty);
    await tester.enterText(find.byType(TextField).last, 'bea');
    await tester.pumpAndSettle();
    await tester.tap(find.byType(PersonTile).first);
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);
    expect(written(), 'For you');
    expect(server.last, sent);

    // Nothing is left to pick a place for.
    await tester.pageBack();
    await tester.pumpAndSettle();
    await share.put({
      'text': '',
      'files': [file('film.mov', 60 * 1024 * 1024, copied: false)],
      'unread': 0,
    });
    await waitFor(tester, () => shows('film.mov is 60 MB. Files must be under 50 MB.'));
    expect(find.byType(ShareScreen), findsNothing);
    core.dispose();
  }, variant: const TargetPlatformVariant({.iOS, .android}));

  testWidgets('what is shared or attached does not go to a server opened meanwhile', (
    tester,
  ) async {
    final share = _ShareSheet(tester);
    await begin(tester);
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square') && core.loaded);
    final first = server;
    server = (await tester.runAsync(FakeServer.start))!;
    addTearDown(first.stop);
    await tester.tap(find.text('You'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Server'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Add a server'));
    await tester.pumpAndSettle();
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => find.byType(SignInScreen).evaluate().isEmpty && core.loaded);
    final [firstOne, secondOne] = core.accounts.all;
    final said = <String>[];
    final listening = core.failures.stream.listen(said.add);
    addTearDown(listening.cancel);

    final notes = File('${folder.path}/notes.txt');
    await tester.runAsync(() => notes.writeAsString('Bring the plans.'));
    Future<void> shareToTown() async {
      await share.put({
        'text': 'Not for the other server',
        'files': [
          {'name': 'notes.txt', 'size': 16, 'path': notes.path},
        ],
        'unread': 0,
      });
      await waitFor(tester, () => shows('Share to'));
      await tester.tap(find.text('Town Square'));
    }

    // The other server has a channel of the same id.
    Future<void> nothingCame(String why) async {
      await waitFor(tester, () => core.accounts.open == firstOne.key && core.loaded);
      // Long enough for it to arrive if it was sent.
      for (var tries = 0; tries < 30; tries++) {
        await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 20)));
        await tester.pump(const Duration(milliseconds: 100));
      }
      expect(said, [why]);
      expect(core.drafts, isEmpty);
      expect(core.attached('town', ''), isEmpty);
      expect(first.fileNames, ['Launch plan.csv']);
      expect(find.byType(ShareScreen), findsNothing);
      said.clear();
      tester.state<NavigatorState>(find.byType(Navigator).first).popUntil((route) => route.isFirst);
      unawaited(core.show(secondOne));
      await waitFor(tester, () => core.accounts.open == secondOne.key && core.loaded);
    }

    // While it is not known yet whether the user may write there.
    void forget() => core.about.remove('town');
    core.addListener(forget);
    await shareToTown();
    for (var tries = 0; tries < 6; tries++) {
      await tester.pump(const Duration(milliseconds: 100));
    }
    core.removeListener(forget);
    unawaited(core.show(firstOne));
    await nothingCame('Another server was opened. Share it again.');

    // Between the text and the files, which wait for the draft to show.
    void follow() {
      if (core.draft('town', '')?.text != 'Not for the other server') return;
      core.removeListener(follow);
      core.drafts = const [];
      unawaited(core.show(firstOne));
    }

    core.addListener(follow);
    await shareToTown();
    await waitFor(tester, () => core.accounts.open == firstOne.key);
    await nothingCame('Another server was opened. Share it again.');
    expect(server.fileNames, ['Launch plan.csv']);

    // While the phone's own picker is open.
    final photos = ImagePickerPlatform.instance = _Photos(folder.path);
    final picked = photos.picking = Completer();
    await tester.tap(find.text('Town Square'));
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);
    await tester.tap(find.byTooltip('Add to message'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Photos and videos'));
    await tester.pumpAndSettle();
    final before = core.workspace;
    unawaited(core.show(firstOne));
    while (core.workspace == before) {
      await tester.pump(const Duration(milliseconds: 20));
    }
    expect(find.byType(Conversation), findsOneWidget);
    picked.complete();
    await tester.pump();
    // The switch closes the screen after a moment.
    tester.state<NavigatorState>(find.byType(Navigator).first).popUntil((route) => route.isFirst);
    await nothingCame('Another server was opened. Attach it again.');
    core.dispose();
  });

  testWidgets('what is shared stays out where the user or the server does not allow it', (
    tester,
  ) async {
    final share = _ShareSheet(tester);
    await begin(tester);
    server.takesFiles = false;
    server.denied.add('create_post');
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square') && core.loaded);
    await share.put({
      'text': '',
      'files': [
        {'name': 'notes.txt', 'size': 16, 'path': '${folder.path}/notes.txt'},
      ],
      'unread': 0,
    });
    await waitFor(tester, () => shows("This server doesn't allow files in messages."));
    expect(find.byType(ShareScreen), findsNothing);
    await tester.pumpAndSettle(const Duration(seconds: 5));

    // The picker fits large text on a small phone.
    tester.view
      ..physicalSize = const Size(320, 568)
      ..devicePixelRatio = 1;
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    await share.put({'text': 'Hello', 'files': <Object>[], 'unread': 0});
    await waitFor(tester, () => shows('Share to'));
    expect(tester.takeException(), isNull);
    // Where the user may not write, the picker stays.
    Future<void> pick(String name) async {
      await tester.enterText(find.byType(TextField), name);
      await tester.pumpAndSettle();
      await tester.tap(find.byType(ListTile).first);
    }

    await pick('Town');
    await waitFor(tester, () => shows('You cannot write in Town Square. Pick another place.'));
    expect(find.byType(Conversation), findsNothing);
    await tester.pump(const Duration(seconds: 5));
    await tester.pumpAndSettle();
    await pick('Cyd');
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);
    expect(find.widgetWithText(TextField, 'Hello'), findsOneWidget);
    expect(find.byTooltip('Add to message'), findsNothing);
    expect(tester.takeException(), isNull);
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
    // The team's menu closes first, and the search stays.
    await tester.tap(find.byType(TeamTitle));
    await tester.pumpAndSettle();
    expect(shows('Mark all as read'), isTrue);
    await back();
    expect(shows('Mark all as read'), isFalse);
    expect((shows('Hiring'), shows('Design'), left), (true, false, 0));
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
    server.say('bea', 'town', 'All done.');
    await waitFor(tester, () => shows('Cyd Moreau is typing…'));
    await tester.pump(const Duration(seconds: 5));
    expect(find.textContaining('typing'), findsNothing);

    await tester.tap(find.byTooltip('Channel details'));
    await tester.pumpAndSettle();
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

  testWidgets('sections are made, sorted, closed and deleted on the server', (tester) async {
    await begin(tester);
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square') && core.loaded);
    double top(String name) => tester.getTopLeft(find.text(name)).dy;
    Future<void> hold(String name, String action) async {
      await tester.longPress(find.text(name));
      await tester.pumpAndSettle();
      await tester.tap(find.text(action));
      await tester.pumpAndSettle();
    }

    expect(top('Design'), lessThan(top('Town Square')));
    await hold('Channels', 'Mark as read');
    await waitFor(tester, () => server.unseen.isEmpty);
    await waitFor(tester, () => core.sections.single.channels.every((row) => !row.unread));

    // A new section starts with the channel that was held.
    await hold('Town Square', 'Move to section');
    expect(shows('Favorites'), isTrue);
    await tester.tap(find.text('New section'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), 'A name that is far too long');
    await tester.pump();
    expect(shows('Use at most 22 characters.'), isTrue);
    await tester.enterText(find.byType(TextField), 'Everyone');
    await tester.pump();
    await tester.tap(find.text('Create'));
    await waitFor(tester, () => core.sections.length == 2);
    await tester.pumpAndSettle();
    expect(core.sections.first.channels.single.name, 'Town Square');
    expect(top('Town Square'), lessThan(top('Channels')));

    await hold('Design', 'Move to section');
    await tester.tap(find.text('Everyone').last);
    await waitFor(tester, () => core.sections.first.channels.length == 2);
    expect(top('Design'), lessThan(top('Town Square')));
    await hold('Everyone', 'Sort');
    await tester.tap(find.text('By hand'));
    await waitFor(tester, () => core.sections.first.sort == .byHand);
    await hold('Design', 'Move down');
    await waitFor(tester, () => top('Town Square') < top('Design'));

    await hold('Everyone', 'Move section down');
    await waitFor(tester, () => top('Channels') < top('Everyone'));
    await hold('Everyone', 'Mute section');
    await waitFor(tester, () => core.sections.last.muted);
    await hold('Everyone', 'Rename');
    await tester.enterText(find.byType(TextField), 'All of us');
    await tester.pump();
    await tester.tap(find.text('Save'));
    await waitFor(tester, () => core.sections.last.title == 'All of us');
    await tester.pumpAndSettle();

    // It is closed at once, and stays so on the server.
    await tester.tap(find.text('All of us'));
    await tester.pumpAndSettle();
    expect(shows('Town Square'), isFalse);
    await waitFor(tester, () => server.sections['made0']!['collapsed'] == true);
    await tester.tap(find.text('All of us'));
    await tester.pumpAndSettle();
    expect(shows('Town Square'), isTrue);

    await hold('All of us', 'Delete section');
    expect(shows('Delete All of us?'), isTrue);
    await tester.tap(find.text('Delete'));
    await waitFor(tester, () => !shows('All of us') && shows('Town Square'));
    expect(core.sections.single.channels, hasLength(3));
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

  testWidgets('the preview of a link comes off the user\'s own message', (tester) async {
    await begin(tester);
    List<Map<String, Object?>> preview(String title) => [
      {
        'type': 'opengraph',
        'url': 'https://example.com/$title',
        'data': {'title': title, 'site_name': 'Example'},
      },
    ];
    server
      ..say('bea', 'design', 'https://example.com/Theirs', embeds: preview('Theirs'))
      ..say('ada', 'design', 'https://example.com/Mine', embeds: preview('Mine'));
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Design') && core.loaded);
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => shows('Theirs') && shows('Mine'));

    Future<void> menu(String title) async {
      await tester.longPress(
        find
            .descendant(
              of: find.ancestor(of: find.text(title), matching: find.byType(Message)),
              matching: find.byType(Blocks),
            )
            .first,
        warnIfMissed: false,
      );
      await tester.pumpAndSettle();
      expect(shows('Copy text'), isTrue);
    }

    await menu('Theirs');
    expect(shows('Remove link preview'), isFalse);
    await tester.tapAt(const Offset(10, 10));
    await tester.pumpAndSettle();
    await menu('Mine');
    await tester.ensureVisible(find.text('Remove link preview'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Remove link preview'));
    await waitFor(tester, () => !shows('Mine'));
    // The message and what else it has stay.
    expect(core.channels['design']!.last.source, 'https://example.com/Mine');
    expect(shows('Theirs'), isTrue);

    // That is no other version of what it says.
    final mine = find.byType(Message).first;
    await tester.longPress(mine);
    await tester.pumpAndSettle();
    expect(shows('View edit history') || shows('Remove link preview'), isFalse);
    await tester.tap(find.text('Edit message'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), 'Never mind the link.');
    await tester.pump();
    await tester.tap(find.byTooltip('Save'));
    await waitFor(tester, () => core.channels['design']!.last.hasVersions);
    await tester.pumpAndSettle();
    await tester.longPress(mine);
    await tester.pumpAndSettle();
    await tester.tap(find.text('View edit history'));
    await waitFor(tester, () => find.textContaining('Earlier version').evaluate().isNotEmpty);
    expect(find.textContaining('Earlier version'), findsOneWidget);
    core.dispose();
  });

  testWidgets('a message of a webhook is forwarded and its file is marked', (tester) async {
    await begin(tester);
    tester.view.physicalSize = const Size(400, 1600);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    server
      ..takeReports()
      ..hook('ada', 'design', 'https://example.com/log', name: 'Alerts')
      ..say(
        'ada',
        'design',
        'The log of last night.',
        file: ('Nightly.txt', utf8.encode('All is well.')),
        props: {'from_webhook': 'true', 'override_username': 'Nightly'},
      );
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Design') && core.loaded);
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => shows('Alerts') && core.channels['design']!.last.canFlag);
    await tester.pumpAndSettle();
    final id = core.channels['design']!.firstWhere((post) => post.author == 'Alerts').id;

    await tester.longPress(find.ancestor(of: find.text('Alerts'), matching: find.byType(Message)));
    await tester.pumpAndSettle();
    final menu = [
      for (final action in tester.widgetList<SheetAction>(find.byType(SheetAction))) action.label,
    ];
    expect(
      menu.where(
        const {
          'Forward',
          'Edit message',
          'About this integration',
          'Delete message',
          'Quarantine for Review',
        }.contains,
      ),
      [
        'Forward',
        'Edit message',
        'About this integration',
        'Delete message',
        'Quarantine for Review',
      ],
    );
    await tester.tap(find.text('Forward'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Town Square').last);
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(FilledButton, 'Forward'));
    await waitFor(tester, () => server.message(server.last) == server.linkTo(id));
    await tester.pumpAndSettle();

    // The file is not Ada's.
    await tester.tap(find.byTooltip('Channel details'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Files'));
    await waitFor(tester, () => shows('Nightly.txt'));
    expect(find.textContaining('Nightly · ', findRichText: true), findsOneWidget);
    expect(find.byType(BotTag), findsOneWidget);
    core.dispose();
  });

  testWidgets('a message takes as many different reactions as the server allows', (tester) async {
    await begin(tester);
    List<Map<String, Object?>> from(String user, List<String> names) => [
      for (final name in names) {'user_id': user, 'emoji_name': name, 'create_at': 1},
    ];
    server
      ..mostReactions = 2
      ..say(
        'bea',
        'design',
        'Full',
        metadata: {
          'reactions': from('cyd', ['tada', 'eyes']),
        },
      )
      ..say(
        'bea',
        'design',
        'Room',
        metadata: {
          'reactions': from('cyd', ['tada']),
        },
      );
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Design') && core.loaded);
    await tester.tap(find.text('Design'));
    PostRow row(String text) => core.channels['design']!.lastWhere((post) => post.source == text);
    await waitFor(
      tester,
      () =>
          (core.channels['design']?.any((post) => post.source == 'Room') ?? false) &&
          !row('Full').canReactAnew,
    );
    await tester.pumpAndSettle();
    Finder message(String text) => find.ancestor(
      of: find.textContaining(text, findRichText: true),
      matching: find.byType(Message),
    );

    await tester.longPress(message('Full'));
    await tester.pumpAndSettle();
    expect(shows('Copy text'), isTrue);
    expect(find.byTooltip('More emoji'), findsNothing);
    await tester.tapAt(const Offset(10, 10));
    await tester.pumpAndSettle();
    // Those it has can still be joined.
    await tester.tap(
      find.descendant(of: message('Full'), matching: find.bySemanticsLabel('tada, 1')),
    );
    await waitFor(tester, () => row('Full').reactions.any((chip) => chip.mine && chip.count == 2));

    await tester.longPress(message('Room'));
    await tester.pumpAndSettle();
    expect(find.byTooltip('More emoji'), findsOneWidget);
    core.dispose();
  });

  testWidgets('what matters is marked, and acknowledged when it asks for it', (tester) async {
    await begin(tester);
    tester.view.physicalSize = const Size(400, 1600);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    server.prioritize();
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Design') && core.loaded);
    await tester.tap(find.text('Design'));
    await waitFor(
      tester,
      () =>
          shows('Important') &&
          shows('Urgent') &&
          shows('1 acknowledged') &&
          shows('Waiting for Bea Ortiz, Cyd Moreau'),
    );
    final urgent = find.ancestor(of: find.text('Urgent'), matching: find.byType(Message));
    final button = find.descendant(
      of: urgent,
      matching: find.widgetWithText(OutlinedButton, 'Acknowledge'),
    );
    final count = find.text('1 acknowledged');
    // Beside the button, but below it where text is large.
    tester.view.physicalSize = const Size(800, 1600);
    await tester.pumpAndSettle();
    expect(tester.getCenter(count).dy, tester.getCenter(button).dy);
    tester.view.physicalSize = const Size(320, 1600);
    await tester.pumpAndSettle();
    expect(tester.getTopLeft(count).dy, greaterThan(tester.getBottomLeft(button).dy));
    expect(tester.getTopLeft(count).dx, tester.getTopLeft(button).dx);
    // There is no button on Ada's own message.
    expect(find.text('Acknowledge'), findsNWidgets(2));

    await tester.tap(button);
    await waitFor(tester, () => shows('Acknowledged by you and 1 other'));
    expect(find.text('Acknowledge'), findsOneWidget);
    await tester.tap(find.text('Acknowledged by you and 1 other'));
    await tester.pumpAndSettle();
    expect(shows('@cyd') && shows('@ada'), isTrue);
    await tester.tap(find.text('Remove your acknowledgement'));
    await waitFor(tester, () => shows('1 acknowledged'));

    // Someone answers what Ada asked.
    server.acknowledge('bea', core.channels['design']!.last.id);
    await waitFor(tester, () => shows('Waiting for Cyd Moreau'));

    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearAllTestValues);
    tester.view.physicalSize = const Size(320, 568);
    await tester.pumpAndSettle();
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
    await expectLater(tester, meetsGuideline(labeledTapTargetGuideline));
    core.dispose();
  });

  testWidgets('a server without priorities shows none', (tester) async {
    await begin(tester);
    server
      ..prioritizes = false
      ..prioritize();
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Design') && core.loaded);
    await tester.tap(find.text('Design'));
    await waitFor(
      tester,
      () => find.textContaining('Do not deploy', findRichText: true).evaluate().isNotEmpty,
    );
    await tester.pumpAndSettle();
    expect(shows('Urgent') || shows('Acknowledge'), isFalse);
    core.dispose();
  });

  testWidgets('a screen reader gets who, when and what can be done', (tester) async {
    final semantics = tester.ensureSemantics();
    await begin(tester);
    final at = DateTime(2026, 12, 2, 9, 41);
    server
      ..say('bea', 'design', 'First', at: at)
      ..say(
        'bea',
        'design',
        'Second',
        at: at.add(const Duration(minutes: 1)),
        metadata: {
          'reactions': [
            {'user_id': 'cyd', 'emoji_name': 'tada', 'create_at': 1},
          ],
        },
      )
      ..say('cyd', 'dm', 'Lunch?', at: at)
      ..hook('cyd', 'design', 'Look here, @ada.', name: 'Alerts', mentions: ['ada']);
    final hooked = server.last;
    server.unseen.add('dm');
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Design') && core.loaded);
    await tester.tap(find.text('Activity'));
    final mention = find.textContaining('Alerts mentioned you', findRichText: true);
    await waitFor(tester, () => mention.evaluate().isNotEmpty);
    expect(tester.getSemantics(mention).label, startsWith('Unread\n'));
    await tester.tap(find.text('Messages'));
    await tester.pumpAndSettle();
    final direct = find.descendant(of: find.byType(MessageTile), matching: find.text('Cyd Moreau'));
    expect(tester.getSemantics(direct).label, startsWith('Unread\nCyd Moreau'));
    await tester.tap(find.text('Home'));
    await tester.pumpAndSettle();
    expect(tester.getSemantics(find.text('Design')).label, startsWith('Unread\nDesign'));
    await tester.tap(find.text('Design'));
    Finder message(String text) => find.ancestor(
      of: find.textContaining(text, findRichText: true),
      matching: find.byType(Message),
    );
    await waitFor(tester, () => message('Second').evaluate().isNotEmpty);
    await tester.pumpAndSettle();

    final second = tester.getSemantics(message('Second'));
    expect(second.label, startsWith('Bea Ortiz, 9:42 AM\nSecond'));
    // Those with the name above their text say it once.
    expect('Bea Ortiz'.allMatches(tester.getSemantics(message('First')).label), hasLength(1));

    final chip = tester.getSemantics(find.bySemanticsLabel('tada, 1'));
    expect(chip.getSemanticsData().hasAction(.tap), isTrue);
    chip.owner!.performAction(chip.id, .tap);
    await waitFor(tester, () => find.bySemanticsLabel('tada, 2').evaluate().isNotEmpty);

    const action = CustomSemanticsAction(label: 'Message actions');
    final id = CustomSemanticsAction.getIdentifier(action);
    expect(second.getSemanticsData().customSemanticsActionIds, contains(id));
    second.owner!.performAction(second.id, .customAction, id);
    await tester.pumpAndSettle();
    expect(shows('Copy text'), isTrue);
    await tester.tapAt(const Offset(10, 10));
    await tester.pumpAndSettle();

    // A long name, a tag and both marks, at the largest text on a small phone.
    unawaited(rust.setSaved(postId: hooked, saved: true));
    unawaited(rust.setPinned(postId: hooked, pinned: true));
    await waitFor(tester, () {
      final post = core.channels['design']!.last;
      return post.saved && post.pinned;
    });
    tester.view
      ..physicalSize = const Size(320, 568)
      ..devicePixelRatio = 1;
    tester.platformDispatcher.textScaleFactorTestValue = 3;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearAllTestValues);
    await tester.pumpAndSettle();
    expect(message('Look here'), findsOneWidget);
    expect(tester.takeException(), isNull);
    semantics.dispose();
    core.dispose();
  });

  testWidgets('a server without emoji offers none', (tester) async {
    await begin(tester);
    server.offersEmoji = false;
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square') && core.loaded);
    await tester.tap(find.text('Town Square'));
    await waitFor(tester, () {
      final posts = core.channels['town'] ?? const [];
      return shows('See you there.') && posts.every((post) => !post.canReactAnew);
    });
    await tester.longPress(find.byType(Message).first);
    await tester.pumpAndSettle();
    expect(shows('Copy text'), isTrue);
    expect(find.byTooltip('More emoji'), findsNothing);
    core.dispose();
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
    await tester.enterText(find.byType(TextField), 'release notes, Deploy, on-call');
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
    // One to an integration names it, and says what it is.
    server.hook('cyd', 'design', 'Build 1843 failed.', name: 'Builds');
    final build = server.last;
    server
      ..say('cyd', 'design', 'One thing between.')
      ..say('bea', 'design', 'On it.', root: build);
    final answered = find.textContaining('Builds: Build 1843 failed.', findRichText: true);
    await waitFor(tester, () => answered.evaluate().isNotEmpty);
    expect(find.descendant(of: answered, matching: find.byType(BotTag)), findsOneWidget);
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
    // The server knows nothing of that section, so there is less to do with it.
    await tester.longPress(find.text('Unreads'));
    await tester.pumpAndSettle();
    expect(find.text('Mark as read'), findsOneWidget);
    expect(find.text('Sort'), findsNothing);
    expect(find.text('Move section down'), findsNothing);
    await tester.tapAt(const Offset(20, 20));
    await tester.pumpAndSettle();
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

  testWidgets('teams are joined, filled, read and left', (tester) async {
    await begin(tester);
    server.teamPeople.remove('cyd');
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square') && core.loaded && core.rights.manage);
    Future<void> choose(String action, {String team = 'Example'}) async {
      await tester.tap(find.text(team));
      await tester.pumpAndSettle();
      await tester.ensureVisible(find.text(action));
      await tester.pumpAndSettle();
      await tester.tap(find.text(action));
      await tester.pump();
    }

    await choose('Mark all as read');
    await tester.pumpAndSettle();
    await tester.tap(find.text('Mark all read'));
    await waitFor(tester, () => server.unseen.isEmpty);
    await waitFor(tester, () => core.sections.single.channels.every((row) => !row.unread));

    // Who is in it, and who runs it.
    await choose('People');
    await waitFor(tester, () => shows('Bea Ortiz'));
    await tester.pumpAndSettle();
    expect(shows('Cyd Moreau'), isFalse);
    await tester.tap(find.text('Bea Ortiz'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Make team admin'));
    await waitFor(tester, () => shows('Admin'));

    // Someone on the server is added, and others get an email.
    await tester.tap(find.byTooltip('Invite people'));
    await waitFor(tester, () => shows('Cyd Moreau'));
    await tester.pumpAndSettle();
    expect(core.invitable['team']!.link, endsWith('/signup_user_complete/?id=teamcode'));
    await tester.tap(find.text('Invite by email'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField).last, 'nobody');
    await tester.pump();
    await tester.tap(find.text('Send invites'));
    await tester.pump();
    expect(find.textContaining('Enter an email address'), findsOneWidget);
    await tester.enterText(find.byType(TextField).last, 'dee@example.com, bea@example.com');
    await tester.pump();
    await tester.tap(find.text('Send invites'));
    await waitFor(tester, () => shows('bea@example.com: This person is already a team member.'));
    expect(server.emailed, ['dee@example.com']);
    await tester.pageBack();
    await tester.pumpAndSettle();
    await tester.tap(find.text('Cyd Moreau'));
    await tester.pump();
    await tester.tap(find.text('Add 1'));
    await waitFor(tester, () => shows('1 person added'));
    await tester.pumpAndSettle();
    await waitFor(tester, () => shows('Cyd Moreau') && shows('Bea Ortiz'));
    await tester.tap(find.text('Cyd Moreau'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Remove from team'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Remove'));
    await waitFor(tester, () => !shows('Cyd Moreau'));
    await tester.pageBack();
    await tester.pumpAndSettle();

    // The one team left to join opens at once.
    await choose('Join another team');
    await waitFor(tester, () => shows('Experiments, and what came of them'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Lab'));
    await waitFor(tester, () => shows('Bench'));
    await tester.pumpAndSettle();
    final said = server.say('bea', 'bench', 'The scale is off by a gram.');
    await waitFor(tester, () => core.sections.last.channels.last.lastPostAt > 0);
    await choose('Leave team', team: 'Lab');
    await tester.pumpAndSettle();
    await tester.tap(find.text('Leave team'));
    await waitFor(tester, () => shows('Town Square') && core.teams.length == 1);
    await tester.pumpAndSettle();
    // A link to a message there no longer opens it.
    unawaited(
      followLink(tester.element(find.byType(ChannelsTab)), server.linkTo(said), disguise: null),
    );
    await waitFor(tester, () => find.textContaining('team you’re not on').evaluate().isNotEmpty);
    expect(find.byType(Conversation), findsNothing);

    await choose('Join another team');
    await waitFor(tester, () => shows('Join with an invite link'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Join with an invite link'));
    await tester.pumpAndSettle();
    final link = find.byType(TextField).last;
    await tester.enterText(link, 'https://chat.example.com/signup_user_complete/?id=labcode');
    await tester.tap(find.text('Join team'));
    await tester.pump();
    expect(find.textContaining('That link is for chat.example.com'), findsOneWidget);
    await tester.enterText(link, 'labcode');
    await tester.pump();
    await tester.tap(find.text('Join team'));
    await waitFor(tester, () => shows('Bench'));
    core.dispose();
  });

  testWidgets('an app no longer acts for the user', (tester) async {
    await begin(tester);
    server.apps = {'planner': ('Planner', 'Adds messages to your plan.'), 'polls': ('Polls', '')};
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square') && (core.me?.hasApps ?? false));
    await tester.tap(find.text('You'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Security'));
    await waitFor(tester, () => shows('Authorized apps'));
    await tester.tap(find.text('Authorized apps'));
    await waitFor(tester, () => shows('Planner') && shows('Polls'));
    await tester.tap(find.text('Planner'));
    await tester.pumpAndSettle();
    expect(shows('Adds messages to your plan.'), isTrue);
    expect(shows('Open its website'), isTrue);
    await tester.tap(find.text('Remove access'));
    await tester.pumpAndSettle();
    expect(shows('Remove access for Planner?'), isTrue);
    await tester.tap(find.text('Remove access'));
    await waitFor(tester, () => !shows('Planner'));
    expect(server.apps!.keys, ['polls']);
    core.dispose();
  });

  testWidgets('authorized apps and words to highlight fit large text', (tester) async {
    await begin(tester);
    server.apps = {
      'planner': (
        'Planner for teams with a very long name',
        'Adds messages to your plan, reminds you of them the day before, and tells the others '
            'when you are done.',
      ),
      'polls': ('Polls', ''),
    };
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square') && (core.me?.hasApps ?? false));
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearAllTestValues);
    tester.view
      ..physicalSize = const Size(320, 568)
      ..devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    Future<void> fits() async {
      expect(tester.takeException(), isNull);
      await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
      await expectLater(tester, meetsGuideline(labeledTapTargetGuideline));
    }

    Future<void> open(String label) async {
      await _reveal(tester, label);
      await tester.tap(find.text(label));
      await tester.pumpAndSettle();
    }

    await tester.pumpAndSettle();
    await tester.tap(find.text('You'));
    await tester.pumpAndSettle();
    await _reveal(tester, 'Security');
    await tester.tap(find.text('Security'));
    await waitFor(tester, () => core.devices != null);
    await _reveal(tester, 'Authorized apps');
    await tester.tap(find.text('Authorized apps'));
    await waitFor(tester, () => core.apps != null);
    await fits();
    await open('Planner for teams with a very long name');
    await fits();
    await tester.ensureVisible(find.text('Remove access'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Remove access'));
    await tester.pumpAndSettle();
    await fits();
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    await tester.pageBack();
    await tester.pumpAndSettle();
    await tester.pageBack();
    await tester.pumpAndSettle();

    await tester.tap(find.text('Home'));
    await tester.pumpAndSettle();
    await _reveal(tester, 'Town Square');
    await tester.tap(find.text('Town Square'));
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);
    await tester.tap(find.byTooltip('Channel details'));
    await tester.pumpAndSettle();
    await open('Notifications');
    await open('Words to highlight here');
    await tester.scrollUntilVisible(
      find.byType(TextField),
      100,
      scrollable: find.byType(Scrollable).last,
    );
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), 'lunch, a word that is longer than its line');
    await tester.testTextInput.receiveAction(.done);
    await waitFor(tester, () => core.about['town']!.words.length == 2);
    await fits();
    core.dispose();
  });

  testWidgets('found messages follow the names and the clock chosen', (tester) async {
    await begin(tester);
    final now = DateTime.now();
    server
      ..nicknames['bea'] = 'Bumble'
      ..say('bea', 'design', 'Fresh icons', at: DateTime(now.year, now.month, now.day, 0, 5));
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Design') && core.loaded);
    await tester.tap(find.byType(TextField));
    await tester.testTextInput.receiveAction(.search);
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), 'fresh');
    await tester.testTextInput.receiveAction(.search);
    await waitFor(tester, () => find.byType(ActivityTile).evaluate().length == 1);
    const display = 'display_settings';
    server
      ..prefer(display, 'name_format', 'username')
      ..prefer(display, 'use_military_time', 'true');
    await waitFor(tester, () => core.found!.rows.single.author == 'bea' && shows('00:05'));
    server
      ..prefer(display, 'name_format', 'nickname_full_name')
      ..prefer(display, 'use_military_time', 'false');
    await waitFor(tester, () => core.found!.rows.single.author == 'Bumble' && shows('12:05 AM'));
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
    await tester.tap(find.text('Browse channels'));
    await waitFor(tester, () => shows('Lunch'));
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
    await waitFor(tester, () => shows('This could not be loaded. Go back and try again.'));
    expect(shows('No messages yet.'), isFalse);
    server.broken = '';
    await tester.pageBack();
    await tester.pumpAndSettle();
    await tester.tap(find.text('Lunch'));
    await waitFor(tester, () => shows('No messages yet.'));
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

/// The phone's photos, where someone picks [_red].
class _Photos(final String folder) extends ImagePickerPlatform {
  ImagePickerOptions? asked;

  /// When the user has picked, if not at once.
  Completer<void>? picking;

  @override
  Future<List<XFile>> getMedia({required MediaOptions options}) async {
    await picking?.future;
    return [XFile((File('$folder/image_picker_2.png')..writeAsBytesSync(_red)).path)];
  }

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

/// Stands in for what the phone keeps of what other apps shared.
class _ShareSheet {
  static const _channel = MethodChannel('matty/share');
  final TestDefaultBinaryMessenger _messenger;
  Map<String, Object>? _waiting;

  /// What the app said it takes.
  Object? limits;

  _ShareSheet(WidgetTester tester) : _messenger = tester.binding.defaultBinaryMessenger {
    _messenger.setMockMethodCallHandler(_channel, (call) async {
      if (call.method == 'waiting') return _waiting != null;
      limits = call.arguments;
      final taken = _waiting;
      _waiting = null;
      return taken;
    });
  }

  Future<void> put(Map<String, Object> shared) async {
    _waiting = shared;
    final call = _channel.codec.encodeMethodCall(const MethodCall('shared'));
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
