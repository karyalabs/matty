import 'dart:io';

import 'package:cupertino_ui/cupertino_ui.dart' show CupertinoTabBar;
import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';
import 'package:matty/activity.dart';
import 'package:matty/channels.dart';
import 'package:matty/conversation.dart';
import 'package:matty/core.dart';
import 'package:matty/files.dart';
import 'package:matty/home.dart';
import 'package:matty/main.dart';
import 'package:matty/message.dart';
import 'package:matty/parts.dart';
import 'package:matty/pictures.dart';
import 'package:matty/src/rust/api/actions.dart' as rust;
import 'package:matty/src/rust/api/rows.dart';
import 'package:matty/src/rust/api/you.dart';
import 'package:matty/you.dart';

import 'rust.dart';
import 'server.dart';

const _phones = TargetPlatformVariant({TargetPlatform.iOS, TargetPlatform.android});

/// The whole app over the real Rust library and the demo workspace.
Finder tabNamed(String name) =>
    find.descendant(of: find.byType(CupertinoTabBar), matching: find.text(name));

void main() {
  setUpAll(loadRust);

  late MattyCore core;

  /// Rust answers on its own threads, so give them real time.
  Future<void> waitFor(WidgetTester tester, bool Function() ready) async {
    for (var tries = 0; !ready() && tries < 200; tries++) {
      await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 20)));
      await tester.pump();
    }
    expect(ready(), isTrue);
  }

  /// Until New message has slid in and lists them.
  Future<void> people(WidgetTester tester) async {
    await tester.pump();
    await tester.pump(const Duration(seconds: 1));
    await waitFor(tester, () => core.people != null);
    await tester.pumpAndSettle();
  }

  Future<void> open(WidgetTester tester, {Pictures? pictures}) async {
    core = MattyCore(pictures: pictures);
    addTearDown(core.dispose);
    await tester.runAsync(() async => core.openDemo());
    await tester.pumpWidget(Core(core: core, child: const MattyApp()));
    await waitFor(tester, () => core.sections.isNotEmpty && core.teams.isNotEmpty);
  }

  ChannelRow channel(String name) =>
      core.sections.expand((s) => s.channels).firstWhere((c) => c.name == name);

  /// Until the conversation that was just asked for has slid in with its
  /// messages.
  Future<void> opened(WidgetTester tester) async {
    final before = find.byType(Conversation).evaluate().length;
    await waitFor(tester, () => find.byType(Conversation).evaluate().length > before);
    await waitFor(tester, () => find.byType(CircularProgressIndicator).evaluate().isEmpty);
    await tester.pumpAndSettle();
  }

  Future<void> openChannel(WidgetTester tester, String name) async {
    await tester.enterText(find.byType(TextField), name);
    await tester.pump();
    await tester.tap(find.widgetWithText(ChannelTile, name));
    await opened(tester);
  }

  Future<void> scrollHome(WidgetTester tester, Finder to, double by) async {
    final home = find.descendant(of: find.byType(ChannelsTab), matching: find.byType(Scrollable));
    await tester.scrollUntilVisible(to, by, scrollable: home.first);
    await tester.ensureVisible(to);
    await tester.pumpAndSettle();
  }

  /// Searches the messages from Home.
  Future<void> search(WidgetTester tester, String terms) async {
    await tester.enterText(find.byType(TextField).first, terms);
    await tester.testTextInput.receiveAction(.search);
    await tester.pump();
    await waitFor(tester, () => core.found?.terms == terms);
    await tester.pumpAndSettle();
  }

  testWidgets('the demo takes a picture and forgets it', (tester) async {
    await open(tester);
    final me = core.me!.id;
    await waitFor(tester, () => core.avatars.containsKey(me));
    final picture = Uint8List.fromList(FakeServer.generated);
    await tester.runAsync(() => setPicture(bytes: picture, name: 'me.png'));
    await waitFor(tester, () => listEquals(core.avatars[me], picture));
    expect(core.me!.hasPicture, isTrue);
    await tester.runAsync(removePicture);
    await waitFor(tester, () => !core.avatars.containsKey(me));
    expect(core.me!.hasPicture, isFalse);
  });

  testWidgets('a channel opens and takes a message', (tester) async {
    await open(tester);
    await openChannel(tester, 'Launch v2');
    final send = find.widgetWithIcon(IconButton, LucideIcons.arrowUp);
    expect(tester.widget<IconButton>(send).onPressed, isNull);

    await tester.enterText(find.byType(TextField), 'Hello from Dart :tada:');
    await tester.pump();
    await tester.tap(send);
    await waitFor(
      tester,
      () => find.text('Hello from Dart 🎉', findRichText: true).evaluate().isNotEmpty,
    );
    expect(tester.widget<TextField>(find.byType(TextField)).controller!.text, isEmpty);
  });

  testWidgets('closing a category hides what is read and keeps what is not', (tester) async {
    await open(tester);
    final section = core.sections.firstWhere(
      (s) => s.channels.any((c) => c.unread) && s.channels.any((c) => !c.unread && c.mentions == 0),
    );
    final unread = section.channels.where((c) => c.unread || c.mentions > 0).length;
    int shown() => tester
        .widgetList<ChannelTile>(find.byType(ChannelTile, skipOffstage: false))
        .where((tile) => section.channels.any((c) => c.id == tile.row.id))
        .length;

    final header = find.widgetWithText(SectionHeader, section.title);
    await tester.scrollUntilVisible(header, 100, scrollable: find.byType(Scrollable).first);
    await tester.tap(header);
    await tester.pumpAndSettle();
    expect(shown(), unread);
  });

  testWidgets('holding a message saves it and opens its thread', (tester) async {
    await open(tester);
    await openChannel(tester, 'Launch v2');
    final message = find.byType(Message).first;
    final id = tester.widget<Message>(message).post.id;

    await tester.longPress(message);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Save message'));
    await tester.pumpAndSettle();
    await waitFor(
      tester,
      () => core.channels[channel('Launch v2').id]!.firstWhere((p) => p.id == id).saved,
    );

    await tester.longPress(message);
    await tester.pumpAndSettle();
    expect(find.text('Remove from saved'), findsOneWidget);
    await tester.tap(find.text('Reply in thread'));
    await opened(tester);
    expect(find.widgetWithText(AppBar, 'Thread'), findsOneWidget);
    await waitFor(tester, () => core.threads[id]?.isNotEmpty ?? false);
    expect(find.byType(Conversation), findsOneWidget);
  });

  testWidgets('Activity lists mentions and replies, and opens them', (tester) async {
    await open(tester);
    // What Rust sends does not draw the tabs that are not open.
    Widget drawn(Type tab) => tester.firstWidget(
      find.descendant(
        of: find.byType(tab, skipOffstage: false),
        matching: find.byType(Scaffold, skipOffstage: false),
      ),
    );
    final before = [ChannelsTab, MessagesTab, ActivityTab, YouTab].map(drawn).toList();
    core.look();
    await tester.pump();
    final again = [ChannelsTab, MessagesTab, ActivityTab, YouTab].map(drawn).toList();
    expect(
      [for (final at in Iterable<int>.generate(4)) identical(before[at], again[at])],
      [false, true, true, true],
    );
    await waitFor(tester, () => core.unreadMentions > 0 && core.activity.any((r) => r.inThread));
    await tester.tap(tabNamed('Activity'));
    await tester.pumpAndSettle();
    expect(find.text('Aiko mentioned you in Launch v2'), findsOneWidget);

    await tester.tap(find.text('Threads'));
    await tester.pumpAndSettle();
    expect(find.text('Aiko mentioned you in Launch v2'), findsNothing);
    await tester.tap(find.byType(ActivityTile).first);
    await opened(tester);
    expect(find.widgetWithText(AppBar, 'Thread'), findsOneWidget);
  });

  testWidgets('nothing on a channel moves while it opens or after', (tester) async {
    await open(tester);
    Map<String, Offset> places() {
      final page = find.byType(Conversation);
      final texts = find.descendant(of: page, matching: find.byType(Text));
      return {
        for (final (index, text) in texts.evaluate().indexed)
          '$index ${(text.widget as Text).data}': (text.renderObject! as RenderBox).localToGlobal(
            .zero,
            ancestor: tester.renderObject(page),
          ),
      };
    }

    // The second time, it still remembers the first.
    for (final name in ['Launch v2', 'Launch v2', 'Design Crit']) {
      if (find.byTooltip('Clear').evaluate().isNotEmpty) {
        await tester.tap(find.byTooltip('Clear'));
      }
      await tester.enterText(find.byType(TextField), name);
      await tester.pump();
      await tester.tap(find.widgetWithText(ChannelTile, name));
      Map<String, Offset>? first;
      for (var frame = 0; frame < 80; frame++) {
        await tester.pump(const Duration(milliseconds: 16));
        if (find.byType(Conversation).evaluate().isNotEmpty) {
          first ??= places();
          expect(places(), first, reason: '$name, frame $frame');
        }
        // Rust has no time to answer before the first frames are drawn.
        if (frame > 1) {
          await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 5)));
        }
      }
      expect(find.byType(Message), findsWidgets);
      await tester.pageBack();
      await tester.pumpAndSettle();
    }
  }, variant: _phones);

  testWidgets('a direct message starts from the list of people', (tester) async {
    await open(tester);
    await waitFor(tester, () => core.messages.any((row) => row.preview.isNotEmpty));
    await tester.tap(find.byTooltip('New message').first);
    await people(tester);
    await tester.enterText(find.byType(TextField), 'theo');
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(ListTile, 'Theo'));
    await opened(tester);
    expect(find.widgetWithText(AppBar, 'Theo'), findsOneWidget);
  });

  testWidgets('what is written and not sent is a draft', (tester) async {
    await open(tester);
    await openChannel(tester, 'Launch v2');
    await tester.enterText(find.byType(TextField), 'Half a thou');
    await tester.pageBack();
    await tester.pumpAndSettle();
    await waitFor(tester, () => core.drafts.isNotEmpty);
    await tester.tap(find.byTooltip('Clear'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Drafts'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Half a thou'));
    await opened(tester);
    expect(find.widgetWithText(TextField, 'Half a thou'), findsOneWidget);
  });

  testWidgets('a message found opens where it is', (tester) async {
    await open(tester);
    await search(tester, 'nobodywrotethis');
    expect(find.text('No message has “nobodywrotethis” in it.'), findsOneWidget);
    await tester.enterText(find.byType(TextField).last, 'release');
    await tester.testTextInput.receiveAction(.search);
    await tester.pump();
    await waitFor(tester, () => find.byType(ActivityTile).evaluate().isNotEmpty);
    final id = tester.widget<ActivityTile>(find.byType(ActivityTile).first).row.postId;
    await tester.tap(find.byType(ActivityTile).first);
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);
    await tester.pumpAndSettle();
    final shown = tester
        .widgetList<Message>(find.byType(Message))
        .map((message) => message.post.id);
    expect(shown, contains(id));
  }, variant: _phones);

  testWidgets('any emoji can be a reaction', (tester) async {
    await open(tester);
    await openChannel(tester, 'Launch v2');
    final id = tester.widget<Message>(find.byType(Message).first).post.id;
    await tester.longPress(find.byType(Message).first);
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('More emoji'));
    await tester.pumpAndSettle();
    await tester.enterText(find.widgetWithText(TextField, 'Search emoji'), 'pizza');
    await tester.pumpAndSettle();
    await tester.tap(find.text('🍕'));
    await tester.pumpAndSettle();
    await waitFor(
      tester,
      () => core.channels[channel('Launch v2').id]!
          .firstWhere((p) => p.id == id)
          .reactions
          .any((r) => r.emoji == '🍕'),
    );
  });

  testWidgets('files, cards and pictures open', (tester) async {
    await open(tester);
    await openChannel(tester, 'Formatting Tour');
    final list = find.byType(ListView).last;
    await tester.dragUntilVisible(
      find.text('Build #1842 · main · 4m 12s'),
      list,
      const Offset(0, 200),
    );
    expect(find.text('Lumen CI'), findsWidgets);
    await tester.dragUntilVisible(find.text('launch-plan.pdf'), list, const Offset(0, 200));
    expect(find.text('879 bytes'), findsOneWidget);
    await tester.tap(find.text('launch-plan.pdf'));
    await waitFor(tester, () => find.textContaining('no server').evaluate().isNotEmpty);

    final gallery = find.byWidgetPredicate(
      (widget) => widget is AttachedImage && widget.image.name == 'mockup-home.png',
    );
    await tester.dragUntilVisible(gallery, list, const Offset(0, 200));
    await waitFor(tester, () => find.bySemanticsLabel('mockup-home.png').evaluate().isNotEmpty);
    await tester.ensureVisible(gallery);
    await tester.pumpAndSettle();
    await tester.tap(gallery);
    await tester.pumpAndSettle();
    expect(find.text('mockup-home.png'), findsOneWidget);
    await tester.fling(find.byType(PageView), const Offset(-300, 0), 1000);
    await tester.pumpAndSettle();
    expect(find.text('mockup-settings.png'), findsOneWidget);
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
    await tester.tap(find.byTooltip('Close'));
    await tester.pumpAndSettle();
    expect(find.byType(ImageScreen), findsNothing);
  }, variant: _phones);

  testWidgets('everything to tap is 44 points or more and has a name', (tester) async {
    final handle = tester.ensureSemantics();
    await open(tester);
    Future<void> check() async {
      await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
      await expectLater(tester, meetsGuideline(labeledTapTargetGuideline));
    }

    for (final tab in ['Messages', 'Activity', 'You', 'Home']) {
      await tester.tap(tabNamed(tab));
      await tester.pumpAndSettle();
      await check();
    }
    for (final list in ['Threads', 'Drafts', 'Saved']) {
      await tester.tap(find.text(list).first);
      if (list == 'Saved') await waitFor(tester, () => core.saved != null);
      await tester.pumpAndSettle();
      await check();
      await tester.pageBack();
      await tester.pumpAndSettle();
    }
    await search(tester, 'release');
    await check();
    await tester.pageBack();
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Clear'));
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('New message').first);
    await people(tester);
    await check();
    await tester.pageBack();
    await tester.pumpAndSettle();
    await scrollHome(tester, find.text('Browse channels'), 300);
    await tester.tap(find.text('Browse channels'));
    await waitFor(tester, () => find.byType(BrowseScreen).evaluate().isNotEmpty);
    await tester.pumpAndSettle();
    await check();
    await tester.tap(find.text('Create'));
    await tester.pumpAndSettle();
    await check();
    for (var back = 0; back < 2; back++) {
      await tester.pageBack();
      await tester.pumpAndSettle();
    }
    await scrollHome(tester, find.byType(SearchBox), -300);
    await openChannel(tester, 'Launch v2');
    await check();
    await tester.tap(find.byTooltip('Channel details'));
    await tester.pumpAndSettle();
    await check();
    await tester.scrollUntilVisible(
      find.text('Members'),
      100,
      scrollable: find.byType(Scrollable).last,
    );
    await tester.pumpAndSettle();
    await check();
    await tester.tap(find.text('Members'));
    await waitFor(tester, () => find.byType(MembersScreen).evaluate().isNotEmpty);
    await tester.pumpAndSettle();
    await check();
    for (var back = 0; back < 2; back++) {
      await tester.pageBack();
      await tester.pumpAndSettle();
    }
    await tester.longPress(find.byType(Message).first);
    await tester.pumpAndSettle();
    await check();
    handle.dispose();
  }, variant: _phones);

  testWidgets('a screen reader hears what a list shows without words', (tester) async {
    tester.view
      ..physicalSize = const Size(400, 1500)
      ..devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    String heard(Finder what) {
      final node = tester.getSemantics(what).getSemanticsData();
      return [
        ...node.label.split('\n'),
        node.value,
        if (node.flagsCollection.isSelected == .isTrue) 'selected',
      ].where((part) => part.isNotEmpty).join(', ');
    }

    await open(tester);
    await waitFor(tester, () => core.messages.any((row) => row.presence != null));
    String home(String name) => heard(find.widgetWithText(HomeRow, name));
    expect(home('Design'), 'Design, Unread');
    expect(home('Launch v2'), 'Launch v2, 1 mention, Unread');
    expect(home('Standup'), 'Standup');
    expect(home('Design Crit'), 'Design Crit, Private');
    expect(heard(tabNamed('Messages')), 'Messages, 1 mention');
    await tester.tap(find.byType(TeamTitle));
    await tester.pumpAndSettle();
    Finder team(String name) =>
        find.descendant(of: find.byType(MenuItemButton), matching: find.text(name));
    expect(heard(team('Lumen Labs')), 'Lumen Labs, 1 mention, Unread, selected');
    expect(heard(team('Open Source')), 'Open Source');
    await tester.tap(team('Lumen Labs'));
    await tester.pumpAndSettle();
    await tester.tap(tabNamed('Messages'));
    await tester.pumpAndSettle();
    expect(
      heard(find.byType(MessageTile).first),
      allOf(startsWith('Lena'), endsWith('Online, Unread')),
    );

    await tester.tap(tabNamed('Home'));
    await tester.pumpAndSettle();
    await openChannel(tester, 'Launch v2');
    await tester.tap(find.byTooltip('Channel details'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Members'));
    await waitFor(tester, () => find.byType(MembersScreen).evaluate().isNotEmpty);
    await tester.pumpAndSettle();
    expect(heard(find.widgetWithText(PersonTile, 'Lena')), 'Lena, @lena, Online');
  });

  testWidgets('the user says how they are, and how the app looks', (tester) async {
    await open(tester);
    await tester.tap(tabNamed('You'));
    await tester.pumpAndSettle();
    Future<void> pick(String row, List<String> choices) async {
      await tester.tap(find.text(row));
      await tester.pumpAndSettle();
      for (final choice in choices) {
        await tester.tap(find.text(choice).last);
        await tester.pumpAndSettle();
      }
    }

    await pick('Availability', ['Do not disturb', 'For 1 hour']);
    await waitFor(tester, () => find.text('Do not disturb').evaluate().isNotEmpty);

    await pick('Set a status', ['Out for lunch', 'Save']);
    await waitFor(tester, () => find.textContaining('Until ').evaluate().isNotEmpty);
    await tester.pumpAndSettle();
    expect(find.text('Out for lunch'), findsOneWidget);
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
    await tester.tap(find.byTooltip('Clear status'));
    await waitFor(tester, () => find.text('Set a status').evaluate().isNotEmpty);

    await tester.tap(find.text('Edit profile'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField).at(0), 'Grace');
    await tester.enterText(find.byType(TextField).at(1), 'Hopper');
    await tester.enterText(find.byType(TextField).at(2), '');
    await tester.tap(find.text('Save'));
    await waitFor(tester, () => find.text('Grace Hopper').evaluate().isNotEmpty);
    await tester.pumpAndSettle();

    Brightness shown() => Theme.of(tester.element(find.text('Appearance'))).brightness;
    expect(shown(), Brightness.light);
    await pick('Appearance', ['Dark']);
    expect(shown(), Brightness.dark);
  });

  testWidgets('every screen fits large text on a small phone, light and dark', (tester) async {
    tester.view
      ..physicalSize = const Size(320, 568)
      ..devicePixelRatio = 1;
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearAllTestValues);
    for (final brightness in Brightness.values) {
      tester.platformDispatcher.platformBrightnessTestValue = brightness;
      await open(tester);
      for (final tab in ['Messages', 'Activity', 'You']) {
        await tester.tap(tabNamed(tab));
        await tester.pumpAndSettle();
      }
      for (final row in ['Set a status', 'Edit profile']) {
        await tester.ensureVisible(find.text(row));
        await tester.pumpAndSettle();
        await tester.tap(find.text(row));
        await tester.pumpAndSettle();
        await tester.pageBack();
        await tester.pumpAndSettle();
      }
      await tester.tap(tabNamed('Home'));
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('New message').first);
      await people(tester);
      await tester.pageBack();
      await tester.pumpAndSettle();
      await search(tester, 'release');
      await tester.pageBack();
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('Clear'));
      await tester.pumpAndSettle();
      await scrollHome(tester, find.text('Browse channels'), 300);
      await tester.tap(find.text('Browse channels'));
      await waitFor(tester, () => find.byType(BrowseScreen).evaluate().isNotEmpty);
      await tester.pumpAndSettle();
      await tester.tap(find.text('Create'));
      await tester.pumpAndSettle();
      for (var back = 0; back < 2; back++) {
        await tester.pageBack();
        await tester.pumpAndSettle();
      }
      await scrollHome(tester, find.byType(SearchBox), -300);
      for (final name in ['Formatting Tour', 'Launch v2']) {
        await openChannel(tester, name);
        await tester.tap(find.byTooltip('Channel details'));
        await tester.pumpAndSettle();
        await tester.dragUntilVisible(
          find.text('Members'),
          find.byType(ListView).last,
          const Offset(0, -200),
        );
        await tester.ensureVisible(find.text('Members'));
        await tester.pumpAndSettle();
        await tester.tap(find.text('Members'));
        await waitFor(tester, () => find.byType(MembersScreen).evaluate().isNotEmpty);
        await tester.pumpAndSettle();
        for (var back = 0; back < 2; back++) {
          await tester.pageBack();
          await tester.pumpAndSettle();
        }
        core.attach(channel(name).id, '', path: 'gone', name: 'A long name for a file.pdf');
        await waitFor(tester, () => find.textContaining('could not read').evaluate().isNotEmpty);
        await tester.fling(find.byType(ListView).last, const Offset(0, 3000), 3000);
        await tester.pumpAndSettle();
        await tester.pageBack();
        await tester.pumpAndSettle();
      }
      await tester.pumpWidget(const SizedBox());
    }
  }, variant: _phones);

  testWidgets('a picture that made room for others loads again', (tester) async {
    await open(tester, pictures: Pictures(most: 1, least: 1, moment: .zero));
    final ids = [for (final section in core.sections) ...section.channels.map((c) => c.id)];
    for (final id in ids) {
      rust.openChannel(channelId: id);
    }
    List<ImageTile> images() => {
      for (final post in core.channels.values.expand((posts) => posts))
        for (final image in post.images) image.fileId: image,
    }.values.toList();
    await waitFor(tester, () => images().length > 1);
    final [first, second, ...] = images();
    await waitFor(tester, () => core.image(first) != null);
    await waitFor(tester, () => core.image(second) != null);
    expect(core.image(first), isNull);
    await waitFor(tester, () => core.image(first) != null);
  });

  test('pictures not looked at go first, and those on screen stay', () {
    final picture = Uint8List(10);
    final pictures = Pictures(most: 30, least: 2, moment: .zero);
    for (final id in ['a', 'b', 'c']) {
      expect(pictures.add(id, picture), isEmpty);
    }
    expect(pictures['a'], picture);
    expect(pictures.add('d', picture), ['b']);
    expect(pictures['b'], isNull);
    // However large, the newest stay.
    expect(pictures.add('e', Uint8List(100)), ['c', 'a']);
    expect(pictures['d'], picture);

    // Else two on screen that do not fit would load each other for ever.
    final shown = Pictures(most: 1, least: 1);
    expect([...shown.add('a', picture), ...shown.add('b', picture)], isEmpty);
  });

  test('a small file that says it is a huge picture is not opened', () async {
    Uint8List png(int side) {
      List<int> number(int value) => [
        for (final shift in const [24, 16, 8, 0]) value >> shift & 255,
      ];
      List<int> part(String name, List<int> bytes) {
        final body = [...name.codeUnits, ...bytes];
        var sum = 0xffffffff;
        for (final byte in body) {
          sum ^= byte;
          for (var bit = 0; bit < 8; bit++) {
            sum = sum & 1 == 1 ? sum >> 1 ^ 0xedb88320 : sum >> 1;
          }
        }
        return [...number(bytes.length), ...body, ...number(sum ^ 0xffffffff)];
      }

      return .fromList([
        ...const [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a],
        ...part('IHDR', [...number(side), ...number(side), 1, 0, 0, 0, 0]),
        ...part('IDAT', zlib.encode(List.filled(100, 0))),
        ...part('IEND', const []),
      ]);
    }

    expect(await MattyCore.fitsInMemory(png(4000)), isTrue);
    expect(await MattyCore.fitsInMemory(png(5000)), isFalse);
    expect(await MattyCore.fitsInMemory(png(30000)), isFalse);
    expect(await MattyCore.fitsInMemory(.fromList('no picture'.codeUnits)), isFalse);
    // Phones open these kinds whole, so what they start with is enough.
    for (final kind in const ['avif', 'heic', 'mif1']) {
      expect(sizeInHeader(.fromList([0, 0, 0, 32, ...'ftyp$kind'.codeUnits])), isFalse);
    }
  });

  test('emoji are drawn larger on iPhone, and nothing else is', () {
    debugDefaultTargetPlatformOverride = .iOS;
    addTearDown(() => debugDefaultTargetPlatformOverride = null);
    String large(String text) => emojiSized(
      text,
      const TextStyle(fontSize: 16),
    ).where((span) => span.style?.fontSize == 20).map((span) => span.text).join('|');
    expect(large('Closed ✅ and ❤️🎉!'), '✅|❤️🎉');
    expect(large('👩‍❤️‍👨 🇮🇳 👍🏽 1️⃣'), '👩‍❤️‍👨|🇮🇳|👍🏽|1️⃣');
    expect(large('12 #tag © 3.50'), isEmpty);
  });
}
