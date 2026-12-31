// What a form does when the server does not take what was typed.

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:matty/bookmarks.dart';
import 'package:matty/channels.dart';
import 'package:matty/groups.dart';
import 'package:matty/sections.dart';

import 'support.dart';

/// Opens [screen] over what shows.
Future<void> open(WidgetTester tester, Widget screen) async {
  final navigator = tester.state<NavigatorState>(find.byType(Navigator).first);
  unawaited(navigator.push(MaterialPageRoute<void>(builder: (_) => screen)));
  await tester.pumpAndSettle();
}

/// Has the server refuse [request] once. What was typed stays there to send
/// again with [button], and then the form closes.
Future<void> tryTwice(WidgetTester tester, String request, String button, String typed) async {
  server.breaks.add(request);
  await tester.tap(find.widgetWithText(TextButton, button).last);
  await waitFor(tester, () => find.byType(SnackBar).evaluate().isNotEmpty);
  expect(find.widgetWithText(TextField, typed), findsOneWidget);
  server.breaks.clear();
  await tester.tap(find.widgetWithText(TextButton, button).last);
  await waitFor(tester, () => find.widgetWithText(TextField, typed).evaluate().isEmpty);
}

void main() {
  setUpAll(loadRust);

  testWidgets('a section waits for the server', (tester) async {
    await begin(tester);
    await enter(tester);
    const categories = 'users/me/teams/team/channels/categories';
    await open(tester, const SectionNameScreen());
    await tester.enterText(find.byType(TextField), 'Projects');
    await tester.pump();
    await tryTwice(tester, 'POST $categories', 'Create', 'Projects');
    final made = core.sections.firstWhere((section) => section.title == 'Projects');
    await open(tester, SectionNameScreen(section: made));
    await tester.enterText(find.byType(TextField), 'Plans');
    await tester.pump();
    await tryTwice(tester, 'PUT $categories', 'Save', 'Plans');
    expect(core.sections.map((section) => section.title), contains('Plans'));
    await stop(tester);
  });

  testWidgets('a bookmark waits for the server', (tester) async {
    await begin(tester);
    server.keepBookmarks();
    await enter(tester);
    await tester.longPress(find.text('Design'));
    await tester.pumpAndSettle();
    await press(tester, find.text('Details'));
    await waitFor(tester, () => find.byType(ChannelDetails).evaluate().isNotEmpty);
    await open(tester, const BookmarkScreen('design'));
    await tester.enterText(find.byType(TextField).first, 'docs.example.com/start');
    await tryTwice(tester, 'POST channels/design/bookmarks', 'Add', 'docs.example.com/start');
    final made = core.about['design']!.bookmarks.rows.last;
    await open(tester, BookmarkScreen('design', bookmark: made));
    await tester.enterText(find.byType(TextField).last, 'Start here');
    await tryTwice(tester, 'PATCH channels/design/bookmarks/${made.id}', 'Save', 'Start here');
    // Nothing changed, so there is nothing to wait for.
    await open(
      tester,
      BookmarkScreen('design', bookmark: core.about['design']!.bookmarks.rows.last),
    );
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(find.byType(BookmarkScreen), findsNothing);
    await stop(tester);
  });

  testWidgets('a group waits for the server', (tester) async {
    await begin(tester);
    server.groups = ['developers'];
    await enter(tester);
    await tester.tap(find.text('You'));
    await tester.pumpAndSettle();
    await open(tester, const GroupsScreen());
    await waitFor(tester, () => shows('developers') || shows('@developers'));
    await open(tester, const GroupEditScreen(null));
    await tester.enterText(find.byType(TextField).first, 'Night watch');
    await waitFor(tester, () => shows('Bea Ortiz'));
    await tester.tap(find.text('Bea Ortiz'));
    await tester.pump();
    await tryTwice(tester, 'POST groups', 'Create', 'Night watch');
    expect(core.groups!.map((group) => group.name), contains('Night watch'));

    // Of its name and its people only one was taken.
    final made = core.groups!.firstWhere((group) => group.name == 'Night watch');
    await tester.tap(find.text('Night watch'));
    await waitFor(tester, () => find.byType(GroupScreen).evaluate().isNotEmpty);
    await open(tester, GroupEditScreen(made));
    await tester.enterText(find.byType(TextField).first, 'Day watch');
    await waitFor(tester, () => shows('Cyd Moreau'));
    await tester.tap(find.text('Cyd Moreau'));
    await tester.pump();
    await tryTwice(tester, 'POST groups/${made.id}/members', 'Save', 'Day watch');
    expect(server.userGroups[made.id]!.$2, {'bea', 'cyd'});
    await stop(tester);
  });
}
