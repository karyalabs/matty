// How often a server that has the phone unlocked asks for it.

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:matty/conversation.dart';
import 'package:matty/guard.dart';
import 'package:matty/sign_in.dart';

import 'support.dart';

void main() {
  setUpAll(loadRust);

  /// Has the phone answer with [unlock], and gives what it was asked for.
  List<String> onUnlock(WidgetTester tester, Future<String> Function() unlock) {
    final asked = <String>[];
    const lock = MethodChannel('matty/guard');
    final phone = tester.binding.defaultBinaryMessenger;
    phone.setMockMethodCallHandler(lock, (call) async {
      if (call.method != 'unlock') return null;
      asked.add((call.arguments as Map)['reason'] as String);
      return unlock();
    });
    addTearDown(() => phone.setMockMethodCallHandler(lock, (_) async => null));
    // It only asks once the app is in front.
    tester.binding.handleAppLifecycleStateChanged(.resumed);
    return asked;
  }

  void wantsUnlock() => server
    ..license = 'enterprise'
    ..config['MobileEnableBiometrics'] = 'true';

  testWidgets('going back from an older Android’s own screen is taken for an answer', (
    tester,
  ) async {
    void to(List<AppLifecycleState> states) =>
        states.forEach(tester.binding.handleAppLifecycleStateChanged);
    var (opens, covered) = (true, false);

    /// The app is back, as often as something covered it.
    Future<void> back() async {
      await waitFor(tester, () => covered, settle: false);
      for (var times = 0; times < 5; times++) {
        await tester.pump(const Duration(milliseconds: 100));
        if (covered) to([.hidden, .inactive, .resumed]);
        covered = false;
      }
      await tester.pumpAndSettle();
    }

    final asked = onUnlock(tester, () async {
      if (opens) return 'open';
      await Future<void>.delayed(const Duration(milliseconds: 10));
      // It covers the app, which hears the answer before it is back.
      to([.inactive, .hidden, .paused]);
      covered = true;
      return 'dismissed';
    });
    await begin(tester);
    wantsUnlock();
    await enter(tester);
    await stop(tester);

    opens = false;
    asked.clear();
    await start(tester);
    await back();
    expect(asked, hasLength(1));
    expect(find.text('Sign out').hitTestable(), findsOneWidget);

    // Leaving the app and coming back asks again.
    to([.inactive, .hidden, .paused, .hidden, .inactive, .resumed]);
    await back();
    expect(asked, hasLength(2));
    opens = true;
    await tester.tap(find.text('Unlock'));
    await waitFor(tester, () => core.guard.shut == null);
    expect(asked, hasLength(3));
    await stop(tester);
  });

  testWidgets('a notification that starts the app only unlocks its own server', (tester) async {
    debugDefaultTargetPlatformOverride = .iOS;
    final asked = onUnlock(tester, () async => 'open');
    final phone = Phone(tester);
    await begin(tester);
    wantsUnlock();
    await enter(tester);
    final first = server;
    addTearDown(first.stop);
    server = (await tester.runAsync(FakeServer.start))!;
    wantsUnlock();
    await tester.tap(find.text('You'));
    await tester.pumpAndSettle();
    await press(tester, find.text('Servers'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Add a server'));
    await tester.pumpAndSettle();
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => find.byType(SignInScreen).evaluate().isEmpty && core.loaded);
    final [one, other] = core.accounts.all;
    expect(core.accounts.current, other);
    await stop(tester);

    asked.clear();
    await phone.tap({'account': one.key, 'channel': 'design', 'root': '', 'post': 'post3'});
    await start(tester);
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);
    expect(core.accounts.current!.key, one.key);
    await waitFor(tester, () => core.guard.shut == null);
    expect(asked, ['Unlock ${one.name}']);

    // Also when it was only away, whichever the phone tells first.
    addTearDown(() => Guard.now = DateTime.now);
    for (final (account, tapsFirst) in [(other, true), (one, false)]) {
      final later = Guard.now().add(const Duration(minutes: 6));
      const <AppLifecycleState>[
        .inactive,
        .hidden,
        .paused,
      ].forEach(tester.binding.handleAppLifecycleStateChanged);
      Guard.now = () => later;
      asked.clear();
      final about = {'account': account.key, 'channel': 'design', 'root': '', 'post': 'post3'};
      if (tapsFirst) await phone.tap(about);
      if (!tapsFirst) phone.tapped = about;
      const <AppLifecycleState>[
        .hidden,
        .inactive,
        .resumed,
      ].forEach(tester.binding.handleAppLifecycleStateChanged);
      await waitFor(tester, () => core.accounts.open == account.key && core.guard.shut == null);
      await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);
      expect(asked, ['Unlock ${account.name}']);
    }
    await stop(tester);
    debugDefaultTargetPlatformOverride = null;
  });
}
