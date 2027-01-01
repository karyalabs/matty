// What integrations send and ask.

import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart' hide FormField;
import 'package:matty/files.dart';
import 'package:matty/integrations.dart';
import 'package:matty/message.dart';
import 'package:matty/src/rust/api/integrations.dart';
import 'package:url_launcher_platform_interface/url_launcher_platform_interface.dart';

import 'support.dart';

void main() {
  setUpAll(loadRust);

  testWidgets('an integration has buttons, menus and forms', (tester) async {
    await begin(tester);
    server.offerDeploy();
    await enter(tester);
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => find.byType(Message).evaluate().isNotEmpty);
    await toNewest(tester);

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
    await waitFor(tester, () => !shows('Only visible to you'));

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

    // Days and times are those the integration takes, where it means them.
    await tap(find.text('Mon, Jan 11, 2027'));
    await tester.pumpAndSettle();
    final days = tester.widget<CalendarDatePicker>(find.byType(CalendarDatePicker));
    expect((days.firstDate, days.lastDate.day), (DateTime(2027, 1, 4), 15));
    await tester.tap(find.text('OK'));
    await tester.pumpAndSettle();
    expect(find.text('Mon, Jan 11, 2027 at 3:00 PM'), findsOneWidget);
    expect(find.text('Times are in Asia/Kolkata time.'), findsOneWidget);
    await tap(find.text('Mon, Jan 11, 2027 at 3:00 PM'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('OK'));
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Switch to text input mode'));
    await tester.pumpAndSettle();
    final time = find.descendant(of: find.byType(Dialog), matching: find.byType(TextField));
    await tester.enterText(time.at(0), '4');
    await tester.enterText(time.at(1), '17');
    await tester.tap(find.text('OK'));
    await tester.pumpAndSettle();
    expect(find.text('Mon, Jan 11, 2027 at 4:30 PM'), findsOneWidget);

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
      'start': '2027-01-11T11:00:00Z',
    });
    expect(server.sent.last['channel_id'], 'design');
    expect(server.sent.last['team_id'], 'team');

    // A choice changes the form, and leaves what is open in it open.
    await tap(find.text('Details'));
    await tap(find.text('Everyone at once'));
    await waitFor(tester, () => shows('I am sure'));
    await tester.pumpAndSettle();
    expect(find.text('Goes to').hitTestable(), findsOneWidget);
    await tap(find.text('Details'));
    await tester.pumpAndSettle();
    final changed = server.sent.last['submission']! as Map<String, Object?>;
    expect(changed['selected_field'], 'rollout');
    // A closed part of it opens when something is missing there.
    expect(find.text('Goes to').hitTestable(), findsNothing);
    expect(shows('When'), isFalse);
    await tap(find.text('Plan it'));
    await tester.pumpAndSettle();
    expect(find.text('This field is required.'), findsNWidgets(2));
    expect(find.text('Matty can’t show this part of the form.'), findsOneWidget);
    await tap(find.text('Phone'));
    await tap(find.text('Web'));
    await tap(find.text('Desktop'));
    await tap(find.text('Desktop'));
    await tap(find.text('None'));
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(ListTile, 'Tue'));
    await tester.tap(find.widgetWithText(ListTile, 'Mon'));
    await tester.tap(find.text('Done'));
    await tester.pumpAndSettle();
    expect(find.text('Mon, Tue'), findsOneWidget);

    // A button opens another form over this one, which hears when it is gone.
    await tap(find.text('Add a note'));
    await waitFor(tester, () => shows('Note'));
    await tester.pumpAndSettle();
    expect(server.sent.last['context'], {'what': 'note'});
    expect(server.sent.last['channel_id'], 'design');
    final note = find.byType(FormScreen).last;
    await tester.enterText(find.descendant(of: note, matching: find.byType(TextField)), 'Ship it');
    await tester.tap(find.text('Add'));
    await waitFor(tester, () => shows('Notes: Ship it.'));
    await tester.pumpAndSettle();
    expect(find.byType(FormScreen), findsOneWidget);
    final returned = server.sent.last['submission']! as Map<String, Object?>;
    expect(returned['places'], ['web', 'phone']);
    expect(returned['on_call'], ['ada:mon', 'bea:mon,tue']);
    expect(returned.containsKey('selected_field'), isFalse);
    // What was filled in is still there.
    expect(find.text('Goes to').hitTestable(), findsOneWidget);
    expect(find.text('Mon, Tue'), findsOneWidget);
    await tap(find.text('I am sure'));
    await tap(find.text('Plan it for later'));
    await waitFor(tester, () => find.byType(FormScreen).evaluate().isEmpty);
    final last = server.sent.last['submission']! as Map<String, Object?>;
    expect((last['name'], last['rollout'], last['sure']), ('Winter', 'all', true));
    expect(last['places'], ['web', 'phone']);
    expect(last['on_call'], ['ada:mon', 'bea:mon,tue']);
    expect(last['when'], 'later');
    expect(last.keys, isNot(contains('plan')));

    // Closing it is told to the integration that asked for that.
    await tap(find.text('Plan'));
    await waitFor(tester, () => find.byType(FormScreen).evaluate().isNotEmpty);
    await tester.tap(find.byType(CloseButton));
    await waitFor(tester, () => server.sent.last['cancelled'] == true);
    expect(find.byType(FormScreen), findsNothing);
    await stop(tester);
  });

  testWidgets('an integration\'s card and form fit large text', (tester) async {
    await begin(tester);
    server.offerDeploy();
    await enter(tester);
    onSmallPhone(tester);
    await tester.pumpAndSettle();
    await reveal(tester, 'Design');
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => find.byType(Message).evaluate().isNotEmpty);
    await toNewest(tester);
    await tester.ensureVisible(find.text('Plan'));
    await tester.pumpAndSettle();
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
    await tester.tap(find.text('Plan'));
    await waitFor(tester, () => find.byType(FormScreen).evaluate().isNotEmpty);
    for (final label in ['Notes (optional)', 'Day', 'Start (optional)', 'Next']) {
      await reveal(tester, label);
      await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
      await expectLater(tester, meetsGuideline(labeledTapTargetGuideline));
      expect(tester.takeException(), isNull);
    }
    await stop(tester);
  });

  testWidgets('pictures written into a message', (tester) async {
    final opened = <String>[];
    UrlLauncherPlatform.instance = Launcher(opened.add);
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
    await enter(tester);
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => find.byType(AttachedImage).evaluate().length == 2);
    await toNewest(tester);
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
    await press(tester, disguised);
    await tester.pumpAndSettle();
    expect(find.textContaining('reads github.com but goes to elsewhere.example'), findsOneWidget);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(opened, [page]);
    // It is not on the server, so its name takes its place.
    await waitFor(tester, () => shows('Floor plan'));
    await press(tester, find.text('Floor plan'));
    await tester.pumpAndSettle();
    expect(find.byType(ImageScreen), findsOneWidget);
    await tester.tap(find.text('Could not load it. Try again'));
    // Not before it is clear that this is not the first of two taps.
    await tester.pump(kDoubleTapTimeout);
    await tester.pump();
    expect(shows('Could not load it. Try again'), isFalse);
    await waitFor(tester, () => shows('Could not load it. Try again'));
    await stop(tester);
  });

  testWidgets('a message is reported to the reviewers', (tester) async {
    await begin(tester);
    server.takeReports();
    await enter(tester, 'Town Square');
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

    await tester.ensureVisible(find.text('Select a reason'));
    await tester.tap(find.text('Select a reason'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Other'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), ' Not for everyone. ');
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('Submit'));
    // It is not sent when the server fails, and still there to send.
    server.breaks.add('POST content_flagging/post/${post.id}/flag');
    await tester.tap(find.text('Submit'));
    await waitFor(tester, () => find.byType(SnackBar).evaluate().isNotEmpty);
    expect(shows('Message sent to Content Reviewers.'), isFalse);
    expect(shows(' Not for everyone. '), isTrue);
    server.breaks.clear();
    await tester.pumpAndSettle();
    // A second try while the server is slow is not a second report.
    final held = server.holds['POST content_flagging/post/${post.id}/flag'] = Completer();
    await tester.tap(find.text('Submit'));
    await tester.pump(const Duration(seconds: 31));
    await waitFor(tester, () => shows('The server did not answer. Try again.'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Submit'));
    await tester.pump();
    held.complete();
    await waitFor(tester, () => server.reports.isNotEmpty);
    expect(server.reports.single.$1, post.id);
    expect(server.reports.single.$2, {'reason': 'Other', 'comment': 'Not for everyone.'});
    await waitFor(tester, () => shows('Message sent to Content Reviewers.'));
    await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 500)));
    expect(server.reports, hasLength(1));
    await stop(tester);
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
    await enter(tester);
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => shows('Show preview'));
    await toNewest(tester);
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
    await stop(tester);
  });

  test('a time nobody touched is sent as it came', () {
    // The clocks in Denver show 1:30 twice that night: this is the second.
    const twice = '2027-11-07T08:30:00Z';
    final answer = Answer(
      const FormField(
        name: 'start',
        label: 'Start',
        hint: '',
        help: '',
        required_: true,
        refreshes: false,
        kind: .day(
          withTime: true,
          start: twice,
          first: '',
          last: '',
          step: 30,
          zone: 'America/Denver',
        ),
      ),
    );
    int? sent() => (answer.filled.value as FilledValue_Time).at;
    expect(answer.at, DateTime.utc(2027, 11, 7, 1, 30));
    expect(sent(), DateTime.parse(twice).millisecondsSinceEpoch);
    answer.at = DateTime.utc(2027, 11, 7, 12);
    expect(sent(), DateTime.utc(2027, 11, 7, 19).millisecondsSinceEpoch);
  });

  testWidgets('a button in the text of a message is pressed there', (tester) async {
    await begin(tester);
    server.say(
      'bea',
      'design',
      'Build 7 is done: [Ship *it*](mmaction://ship?ticket=7&to=eu) [Not](mmaction://n.o)',
    );
    await enter(tester);
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => find.byType(InTextButton).evaluate().isNotEmpty);
    await tester.pumpAndSettle();
    // What the server would refuse is only text.
    expect(tester.widget<InTextButton>(find.byType(InTextButton)).name, 'Ship it');
    // It grows with the text, once.
    final size = tester.getSize(find.text('Ship it'));
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    await tester.pumpAndSettle();
    final large = tester.getRect(find.text('Ship it'));
    expect(large.width / size.width, moreOrLessEquals(2, epsilon: .1));
    tester.platformDispatcher.clearTextScaleFactorTestValue();
    await tester.pumpAndSettle();

    // Its integration then sends the user to another channel.
    await tester.tap(find.text('Ship it'));
    await tester.tap(find.text('Ship it'));
    await tester.pump();
    expect(core.acting, hasLength(1));
    await waitFor(tester, () => server.pressed.isNotEmpty && core.acting.isEmpty);
    expect(server.pressed, ['ship {ticket: 7, to: eu}']);
    await waitFor(tester, () => shows('Message Hiring'));
    await tester.pageBack();
    await tester.pumpAndSettle();
    expect(shows('Message Hiring'), isFalse);
  });

  testWidgets('short facts of an integration go below each other in large text', (tester) async {
    await begin(tester);
    server.say(
      'bea',
      'design',
      'Checkout is slow.',
      props: {
        'mm_blocks': [
          {
            'type': 'fields',
            'fields': [
              {'label': 'Status', 'value': 'Degraded', 'short': true},
              {'label': 'On call', 'value': 'Eve', 'short': true},
            ],
          },
        ],
      },
    );
    await enter(tester);
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => shows('Degraded'));
    await tester.pumpAndSettle();
    double top(String words) => tester.getRect(find.text(words)).top;
    expect(top('On call'), top('Status'));

    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    await tester.pumpAndSettle();
    expect(top('On call'), greaterThan(top('Degraded')));
  });

  testWidgets('a message laid out in blocks works like one with cards', (tester) async {
    Map<String, Object?> says(String text) => {'type': 'text', 'text': text};
    await begin(tester);
    server.say(
      'bea',
      'design',
      'Release 7 is ready.',
      props: {
        'mm_blocks': [
          {
            'type': 'container',
            'flow': 'horizontal',
            'border': true,
            'gap': 'small',
            'content': [
              {
                'type': 'button',
                'text': '**Promote**',
                'action_id': 'promote',
                'query': {'to': 'eu'},
              },
              {
                'type': 'static_select',
                'placeholder': 'Next step',
                'action_id': 'next',
                'options': [
                  {'text': 'Wait a day', 'value': 'wait'},
                ],
              },
            ],
          },
          {'type': 'something new'},
          {
            'type': 'column_set',
            'columns': [
              {
                'type': 'column',
                'items': [
                  {'type': 'button', 'text': 'Off', 'action_id': 'off', 'disabled': true},
                ],
              },
              {
                'type': 'column',
                'width': 'stretch',
                'items': [says('It takes the width that the button leaves')],
              },
            ],
          },
          {
            'type': 'collapsible',
            'collapsed': true,
            'header': [says('12 changes')],
            'content': [says('Faster search')],
          },
          {
            'type': 'container',
            'max_height': 'small',
            'content': [for (var line = 1; line < 20; line++) says('Line $line')],
          },
        ],
      },
    );
    await enter(tester);
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => shows('Promote'));
    await toNewest(tester);

    // Not on the message either, which would open its thread.
    await tester.ensureVisible(find.text('Off'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Off'));
    await tester.pumpAndSettle();
    expect(shows('Thread'), isFalse);
    final off = tester.getRect(
      find.ancestor(of: find.text('Off'), matching: find.byType(OutlinedButton)),
    );
    final beside = tester.getRect(
      find.text('It takes the width that the button leaves', findRichText: true),
    );
    expect(beside.left, off.right + 12);

    expect(shows('Faster search'), isFalse);
    await tester.ensureVisible(find.text('12 changes'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('12 changes'));
    await tester.pumpAndSettle();
    expect(shows('Faster search'), isTrue);
    await tester.tap(find.text('12 changes'));
    await tester.pumpAndSettle();
    expect(shows('Faster search'), isFalse);

    expect(find.text('Line 19').hitTestable(), findsNothing);
    await tester.ensureVisible(find.text('Show more'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Show more'));
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('Line 19'));
    await tester.pumpAndSettle();
    expect(find.text('Line 19').hitTestable(), findsOneWidget);
    expect(shows('Show more'), isFalse);

    await tester.ensureVisible(find.text('Next step'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Next step'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Wait a day'));
    await waitFor(tester, () => server.pressed.isNotEmpty && shows('Message Hiring'));
    expect(server.pressed, ['next wait']);
    await tester.pageBack();
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('Promote'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Promote'));
    await waitFor(tester, () => server.pressed.length == 2);
    expect(server.pressed.last, 'promote {to: eu}');
    await waitFor(tester, () => shows('Message Hiring'));
    await tester.pumpAndSettle();
  });

  test('what was entered stays when its form comes again', () {
    FormField asks(FieldKind kind) => FormField(
      name: 'it',
      label: '',
      hint: '',
      required_: false,
      help: '',
      refreshes: false,
      kind: kind,
    );
    FormField boxes(Map<String, String> choices, [List<String> start = const []]) => asks(
      .checks(
        list: ChoiceList(
          source: .listed,
          listed: [
            for (final MapEntry(:key, :value) in choices.entries) Choice(value: key, label: value),
          ],
          start: start,
        ),
      ),
    );

    final places = Answer(boxes({'web': 'Web', 'phone': 'Phone'}));
    expect(places.isEntered, isFalse);
    places.chosen = startOf((boxes({'web': 'Web'}, ['web']).kind as FieldKind_Checks).list);
    expect(places.isEntered, isTrue);
    // One is called something else, and one is gone.
    expect(places.fit(boxes({'web': 'Website', 'desktop': 'Desktop'})), isTrue);
    expect(places.chosen.single.label, 'Website');
    expect(places.fit(boxes({'desktop': 'Desktop'})), isFalse);

    FormField days(Map<String, String> people) => asks(
      .matrix(
        rows: [
          for (final MapEntry(:key, :value) in people.entries)
            MatrixRow(value: key, label: value, start: const []),
        ],
        columns: const [
          Choice(value: 'mon', label: 'Mon'),
          Choice(value: 'tue', label: 'Tue'),
        ],
        many: true,
      ),
    );
    final onCall = Answer(days({'1': 'Ada', '2': 'Ada'}))
      ..rows = [
        ['mon'],
        ['tue'],
      ];
    expect(onCall.fit(days({'2': 'Ada B.', '3': 'Bea', '1': 'Ada'})), isTrue);
    expect(onCall.rows, [
      ['tue'],
      <String>[],
      ['mon'],
    ]);
  });
}
