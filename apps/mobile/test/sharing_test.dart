// What other apps share with Matty.

import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:matty/conversation.dart';
import 'package:matty/sharing.dart';
import 'package:matty/sign_in.dart';
import 'package:matty/src/rust/api/account.dart' as rust;
import 'package:matty/terms.dart';

import 'support.dart';

/// Stands in for the phone, which hands over what was shared only once.
class Shares {
  static const _channel = MethodChannel('matty/share');
  final TestDefaultBinaryMessenger _phone;
  String? _waiting;

  Shares(WidgetTester tester) : _phone = tester.binding.defaultBinaryMessenger {
    _phone.setMockMethodCallHandler(_channel, (call) async {
      if (call.method == 'waiting') return _waiting != null;
      final text = _waiting;
      _waiting = null;
      return text == null ? null : {'text': text, 'files': <Object>[]};
    });
    addTearDown(() => _phone.setMockMethodCallHandler(_channel, (_) async => null));
  }

  Future<void> share(String text) async {
    _waiting = text;
    final call = _channel.codec.encodeMethodCall(const MethodCall('shared'));
    await _phone.handlePlatformMessage(_channel.name, call, (_) {});
  }
}

void main() {
  setUpAll(loadRust);

  bool offered() => find.byType(ShareScreen).evaluate().isNotEmpty;

  /// Waits for another screen that offers it than the one there before [change].
  Future<void> again(WidgetTester tester, Future<void> Function() change) async {
    final before = tester.state(find.byType(ShareScreen));
    await change();
    await waitFor(tester, () => offered() && tester.state(find.byType(ShareScreen).last) != before);
    expect(find.byType(ShareScreen), findsOneWidget);
  }

  /// Picks Design, where [text] is in the box then.
  Future<void> pick(WidgetTester tester, String text) async {
    await tester.tap(find.descendant(of: find.byType(ShareScreen), matching: find.text('Design')));
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty && shows(text));
    expect(offered(), isFalse);
  }

  testWidgets('what is shared goes to a channel, or away with its screen', (tester) async {
    final phone = Shares(tester);
    await begin(tester);
    await enter(tester);
    await phone.share('A link');
    await waitFor(tester, offered);
    // Looking something up in another app first leaves the screen as it is.
    final screen = tester.state(find.byType(ShareScreen));
    for (var away = 0; away < 2; away++) {
      const <AppLifecycleState>[
        .inactive,
        .hidden,
        .paused,
        .hidden,
        .inactive,
        .resumed,
      ].forEach(tester.binding.handleAppLifecycleStateChanged);
      await tester.pumpAndSettle(const Duration(seconds: 1));
      expect(tester.state(find.byType(ShareScreen)), screen);
    }
    await pick(tester, 'A link');
    // The latest is what counts.
    await phone.share('Another link');
    await waitFor(tester, offered);
    await again(tester, () => phone.share('A third link'));
    await tester.pageBack();
    await tester.pumpAndSettle();
    core.look();
    await tester.pumpAndSettle(const Duration(seconds: 1));
    expect(offered(), isFalse);
    await stop(tester);
  });

  testWidgets('what is shared outlasts a session that ended', (tester) async {
    final phone = Shares(tester);
    await begin(tester);
    await enter(tester);
    await stop(tester);
    // The app starts with what it knew, before the server says no.
    await phone.share('A link');
    await start(tester);
    await waitFor(tester, offered);
    server.ended = true;
    rust.resumed(long: true);
    await waitFor(tester, () => find.byType(ServerScreen).evaluate().isNotEmpty);
    expect(offered(), isFalse);

    server.ended = false;
    await tester.tap(find.text('Continue'));
    await waitFor(tester, () => find.byType(SignInScreen).evaluate().isNotEmpty);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, offered);
    await pick(tester, 'A link');
    await stop(tester);
  });

  testWidgets('what is shared waits until terms are accepted', (tester) async {
    final phone = Shares(tester);
    await begin(tester);
    server
      ..license = 'enterprise'
      ..config['EnableCustomTermsOfService'] = 'true';
    await enter(tester);
    await stop(tester);
    server.answers['GET terms_of_service'] = {'id': 'new', 'text': 'Be kind.'};
    final held = server.holds['GET terms_of_service'] = Completer();
    await phone.share('A link');
    await start(tester);
    await waitFor(tester, offered, settle: false);
    held.complete();
    await waitFor(tester, () => find.byType(TermsScreen).evaluate().isNotEmpty);
    expect(offered(), isFalse);
    await tester.tap(find.text('I Agree'));
    await waitFor(tester, offered);
    await pick(tester, 'A link');
    await stop(tester);
  });

  testWidgets('what is shared can go to another server', (tester) async {
    final phone = Shares(tester);
    await begin(tester);
    await enter(tester);
    final first = server;
    addTearDown(first.stop);
    server = (await tester.runAsync(FakeServer.start))!;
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
    core.nameServer(one, 'The first');
    await phone.share('A link');
    await waitFor(tester, offered);
    await tester.tap(find.text('Server'));
    await tester.pumpAndSettle();
    await again(tester, () => tester.tap(find.text('The first')));
    expect(core.accounts.current, one);
    await pick(tester, 'A link');
    expect(core.draft('design', '')?.text, 'A link');
    expect(core.accounts.current, isNot(other));
    await stop(tester);
  });
}
