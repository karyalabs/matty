// A server that has the phone ask who holds it.

import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:matty/conversation.dart';
import 'package:matty/guard.dart';
import 'package:matty/home.dart';
import 'package:matty/sign_in.dart';

import 'support.dart';

/// Stands in for the phone's side of the lock.
class Lock {
  /// What comes of asking: `open`, `canceled`, `failed` or `unsecured`.
  String answer = 'open';

  /// How often the user was asked, and for what.
  final asked = <String>[];

  /// When the user answers, if not at once.
  Completer<void>? answers;

  Lock(WidgetTester tester) {
    const channel = MethodChannel('matty/guard');
    final phone = tester.binding.defaultBinaryMessenger;
    phone.setMockMethodCallHandler(channel, (call) async {
      switch (call.method) {
        case 'unlock':
          asked.add((call.arguments as Map)['reason'] as String);
          await answers?.future;
          return answer;
        case 'biometry':
          return 'face';
        case _:
          return null;
      }
    });
    addTearDown(() => phone.setMockMethodCallHandler(channel, (_) async => null));
  }
}

void main() {
  setUpAll(loadRust);

  void lock(FakeServer server) => server
    ..license = 'enterprise'
    ..config['MobileEnableBiometrics'] = 'true';

  var passed = Duration.zero;
  setUp(() => Guard.now = () => DateTime.now().add(passed));
  tearDown(() => Guard.now = DateTime.now);

  /// The user leaves the app for [away], and is back.
  Future<void> leave(WidgetTester tester, Duration away) async {
    for (final state in const <AppLifecycleState>[.inactive, .hidden, .paused]) {
      tester.binding.handleAppLifecycleStateChanged(state);
    }
    passed += away;
    for (final state in const <AppLifecycleState>[.hidden, .inactive, .resumed]) {
      tester.binding.handleAppLifecycleStateChanged(state);
    }
    await tester.pumpAndSettle();
  }

  const long = Duration(minutes: 6);

  Future<void> goLocked(WidgetTester tester) async {
    await begin(tester);
    lock(server);
    await enter(tester);
    await waitFor(tester, () => core.accounts.current?.rules?.unlock ?? false);
  }

  testWidgets('the phone asks once, and then not for a while', (tester) async {
    debugDefaultTargetPlatformOverride = .iOS;
    final phone = Lock(tester);
    await goLocked(tester);
    expect(phone.asked, hasLength(1), reason: 'who signs in was asked before the password');

    await leave(tester, const Duration(minutes: 1));
    expect(phone.asked, hasLength(1));
    await leave(tester, long);
    expect(phone.asked, hasLength(2));
    expect(core.guard.shut, isNull);

    // Giving up leaves a way on: once more, or out.
    phone.answer = 'canceled';
    await leave(tester, long);
    expect(phone.asked, hasLength(3));
    expect(find.text('Unlock with Face ID').hitTestable(), findsOneWidget);
    expect(find.text('Sign out').hitTestable(), findsOneWidget);
    expect(find.text('Design').hitTestable(), findsNothing);
    phone.answer = 'open';
    await tester.tap(find.text('Unlock with Face ID'));
    await tester.pumpAndSettle();
    expect(phone.asked, hasLength(4));
    expect(find.text('Design').hitTestable(), findsOneWidget);

    // Also right after the app starts.
    await stop(tester);
    await start(tester);
    await waitFor(tester, () => shows('Design') && core.guard.shut == null);
    expect(phone.asked, hasLength(5));
    await stop(tester);
    debugDefaultTargetPlatformOverride = null;
  });

  testWidgets('signing out from the lock shows nothing of the server', (tester) async {
    final phone = Lock(tester);
    await goLocked(tester);
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);
    phone.answer = 'canceled';
    await leave(tester, long);
    expect(core.guard.shut, Shut.locked);

    // The server takes its time, and meanwhile the app is left and opened.
    final held = server.holds['POST users/logout'] = Completer();
    await tester.tap(find.text('Sign out').hitTestable());
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(FilledButton, 'Sign out').hitTestable());
    await tester.pump();
    expect(find.byType(Conversation), findsNothing, reason: 'the lock fades');
    await tester.pumpAndSettle();
    await leave(tester, const Duration(seconds: 1));
    core.look();
    await tester.pumpAndSettle();
    expect(find.byType(Conversation), findsNothing);
    expect(find.byType(Shell), findsNothing);
    held.complete();
    await waitFor(tester, () => find.byType(ServerScreen).evaluate().isNotEmpty);
    await stop(tester);
  });

  testWidgets('going from a locked server to another leaves none of its screens', (tester) async {
    final phone = Lock(tester);
    await goLocked(tester);
    final first = server;
    addTearDown(first.stop);
    server = (await tester.runAsync(FakeServer.start))!..hasLab = true;
    await tester.tap(find.text('You'));
    await tester.pumpAndSettle();
    await press(tester, find.text('Servers'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Add a server'));
    await tester.pumpAndSettle();
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => find.byType(SignInScreen).evaluate().isEmpty && core.loaded);
    final [locked, open] = core.accounts.all;
    unawaited(core.show(locked));
    await waitFor(tester, () => core.accounts.current == locked && core.loaded);

    await tester.tap(find.text('Design'));
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);
    phone.answer = 'canceled';
    await leave(tester, long);
    expect(core.guard.shut, Shut.locked);
    await tester.tap(find.text('Go to ${open.exactName}'));
    // From the first moment without the lock.
    for (var tries = 0; core.guard.shut != null && tries < 200; tries++) {
      await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 10)));
      await tester.pump();
    }
    // The first frame since then.
    await tester.pump();
    expect(core.accounts.current, open);
    expect(find.byType(Conversation), findsNothing);
    await waitFor(tester, () => core.loaded);
    expect(core.guard.shut, isNull);
    await stop(tester);
  });
}
