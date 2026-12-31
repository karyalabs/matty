// A tablet, which shows the lists and a conversation beside each other, and a
// small one that is turned.

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:matty/channels.dart';
import 'package:matty/conversation.dart';

import 'support.dart';

void main() {
  setUpAll(loadRust);

  const lying = Size(960, 600);
  const standing = Size(600, 960);
  Future<void> turn(WidgetTester tester, Size size) async {
    tester.view.physicalSize = size;
    await tester.pumpAndSettle();
  }

  /// What went wrong shows, whichever part is there to say it.
  Future<void> fails(WidgetTester tester) async {
    core.failures.add('That did not work.');
    await tester.pumpAndSettle();
    expect(find.text('That did not work.').hitTestable(), findsOneWidget);
    await tester.pumpAndSettle(const Duration(seconds: 5));
    expect(find.text('That did not work.'), findsNothing);
  }

  final name = find.descendant(
    of: find.byType(EditChannelScreen),
    matching: find.byType(TextField),
  );
  final field = find.widgetWithText(TextField, 'Drawings');
  final list = find.text('Town Square');

  testWidgets('a turned tablet keeps what is open and typed', (tester) async {
    await begin(tester);
    await turn(tester, lying);
    await enter(tester);
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);
    expect(find.byType(BackButton), findsNothing);
    expect(list.hitTestable(), findsWidgets);

    // A form over the conversation, and a screen over the list.
    await tester.tap(find.byTooltip('Channel details'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Edit'));
    await tester.pumpAndSettle();
    await tester.enterText(name.first, 'Drawings');
    await tester.tap(find.text('You').first);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Edit profile'));
    await tester.pumpAndSettle();
    expect(shows('Job title'), isTrue);

    await turn(tester, standing);
    expect(field.hitTestable(), findsOneWidget);
    expect(tester.getSize(find.byType(EditChannelScreen)), standing);
    await turn(tester, lying);
    expect(field.hitTestable(), findsOneWidget);
    expect(find.text('Job title').hitTestable(), findsOneWidget);

    // Back goes to the conversation, and from there to the list.
    await turn(tester, standing);
    for (var back = 0; back < 2; back++) {
      await tester.tap(find.byType(BackButton).hitTestable());
      await tester.pumpAndSettle();
    }
    expect(find.byType(EditChannelScreen), findsNothing);
    await fails(tester);
    expect(find.byType(Conversation).hitTestable(), findsOneWidget);
    // All of it fits now, down to the box to write in.
    expect(find.byTooltip('Newest messages').hitTestable(), findsNothing);
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    expect(find.byType(Conversation), findsNothing);
    expect(find.text('Job title').hitTestable(), findsOneWidget);
    await tester.pageBack();
    await tester.pumpAndSettle();
    await tester.tap(find.text('Home'));
    await tester.pumpAndSettle();

    // It opens over the list now, with the way back in its bar.
    await tester.tap(list.hitTestable().first);
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);
    expect(tester.getSize(find.byType(Conversation)), standing);
    await tester.pageBack();
    await tester.pumpAndSettle();
    expect(find.byType(Conversation), findsNothing);
    expect(list.hitTestable(), findsWidgets);
    await fails(tester);
    // Also on a screen over all of it that asks something.
    final root = tester.state<NavigatorState>(find.byType(Navigator).first);
    unawaited(root.push(MaterialPageRoute<void>(builder: (_) => const Scaffold())));
    await tester.pumpAndSettle();
    unawaited(
      showDialog<void>(
        context: root.context,
        builder: (_) => const AlertDialog(title: Text('Sure?')),
      ),
    );
    await tester.pumpAndSettle();
    core.failures.add('That did not work.');
    await tester.pumpAndSettle();
    expect(shows('That did not work.'), isTrue);
    root.popUntil((route) => route.isFirst);
    await tester.pumpAndSettle(const Duration(seconds: 5));
    await turn(tester, lying);
    await fails(tester);
    expect(shows('Pick a conversation to read it here.'), isTrue);
    await stop(tester);
  });

  testWidgets('a tablet first held upright moves the conversation beside the list', (tester) async {
    await begin(tester);
    await turn(tester, standing);
    await enter(tester);
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);
    await tester.enterText(find.byType(TextField), 'A draft');
    await tester.pump();
    await turn(tester, lying);
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);
    expect(tester.getSize(find.byType(Conversation)).width, lessThan(700));
    expect(list.hitTestable(), findsWidgets);
    await waitFor(tester, () => find.widgetWithText(TextField, 'A draft').evaluate().isNotEmpty);
    await stop(tester);
  });

  testWidgets('a form over the conversation stays when a tablet is turned', (tester) async {
    await begin(tester);
    await turn(tester, standing);
    await enter(tester);
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);
    await tester.tap(find.byTooltip('Channel details'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Edit'));
    await tester.pumpAndSettle();
    await tester.enterText(name.first, 'Drawings');
    await turn(tester, lying);
    expect(field.hitTestable(), findsOneWidget);
    await stop(tester);
  });
}
