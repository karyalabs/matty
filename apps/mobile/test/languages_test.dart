// Writing and reading languages that are written from the right or with an
// input method, and what a screen reader says of messages.

import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter/semantics.dart' show SemanticsNode;
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:matty/conversation.dart';
import 'package:matty/direction.dart';
import 'package:matty/form.dart';
import 'package:matty/message.dart';
import 'package:matty/suggestions.dart';
import 'package:matty/src/rust/api/actions.dart' as rust;

import 'support.dart';

void main() {
  setUpAll(loadRust);

  Future<void> openTown(WidgetTester tester) async {
    await enter(tester, 'Town Square');
    await tester.tap(find.text('Town Square'));
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);
  }

  Finder said(String text) => written(text);

  /// Where the words that [text] is part of are drawn, first to last line.
  Rect drawn(WidgetTester tester, String text) {
    final words = tester.renderObject<RenderParagraph>(
      find.descendant(of: said(text).last, matching: find.byType(RichText), matchRoot: true),
    );
    final whole = TextSelection(
      baseOffset: 0,
      extentOffset: words.text.toPlainText(includeSemanticsLabels: false).length,
    );
    final boxes = words.getBoxesForSelection(whole).map((box) => box.toRect());
    return boxes.reduce((a, b) => a.expandToInclude(b)).shift(words.localToGlobal(.zero));
  }

  testWidgets('a message goes the way it is written, part by part', (tester) async {
    await begin(tester);
    await openTown(tester);
    server.say(
      'bea',
      'town',
      'שלום לכולם!\n\nHello all!\n\n- פריט\n- Item\n\n> ציטוט\n\n```\nקוד = 1\n```',
    );
    await waitFor(tester, () => said('Hello all!').evaluate().isNotEmpty);

    final message = tester.getRect(find.byType(Blocks).first);
    expect(drawn(tester, 'שלום').right, moreOrLessEquals(message.right, epsilon: 1));
    expect(drawn(tester, 'Hello').left, moreOrLessEquals(message.left, epsilon: 1));
    // The sign at the end of the sentence is at its left.
    final words = tester.renderObject<RenderParagraph>(said('שלום').last);
    double at(int offset) => words
        .getBoxesForSelection(TextSelection(baseOffset: offset, extentOffset: offset + 1))
        .single
        .left;
    expect(at('שלום לכולם'.length), lessThan(at(0)));

    final bullets = find.text('•');
    expect(tester.getCenter(bullets.first).dx, greaterThan(drawn(tester, 'פריט').right));
    expect(tester.getCenter(bullets.last).dx, lessThan(drawn(tester, 'Item').left));
    // A quote's bar is where its words begin.
    expect(drawn(tester, 'ציטוט').right, moreOrLessEquals(message.right - 15, epsilon: 1));
    // The @ of a name stays before it.
    server.say('bea', 'town', 'مرحبا @ada!', mentions: ['ada']);
    await waitFor(tester, () => said('مرحبا').evaluate().isNotEmpty);
    final greeting = tester.renderObject<RenderParagraph>(said('مرحبا').last);
    double where(String sign) {
      final at = greeting.text.toPlainText(includeSemanticsLabels: false).indexOf(sign);
      final box = TextSelection(baseOffset: at, extentOffset: at + 1);
      return greeting.getBoxesForSelection(box).single.left;
    }

    expect(where('@'), lessThan(where('d')));
    // Code starts at the left.
    expect(drawn(tester, 'קוד').left, moreOrLessEquals(message.left + 12, epsilon: 1));
  });

  testWidgets('links, code, emoji and tables keep their order beside Hebrew', (tester) async {
    await begin(tester);
    await openTown(tester);
    server.say(
      'bea',
      'town',
      'ראו [first **second**](https://example.com) בב\n\n'
          'Use `שם = 1;` here\n\n'
          '| qq | rr |\n|---:|:---|\n| שלום | טוב |\n| x | y |',
    );
    await waitFor(tester, () => said('ראו').evaluate().isNotEmpty);
    double left(String of, String sign) {
      final words = tester.renderObject<RenderParagraph>(said(of).last);
      final at = words.text.toPlainText(includeSemanticsLabels: false).indexOf(sign);
      final box = TextSelection(baseOffset: at, extentOffset: at + 1);
      return words.localToGlobal(words.getBoxesForSelection(box).single.toRect().topLeft).dx;
    }

    expect(left('ראו', 'first'), lessThan(left('ראו', 'second')));
    // It ends at the right, as code does.
    expect(left('Use', 'ש'), lessThan(left('Use', ';')));
    // Every cell of a column is on the side the column has.
    expect(drawn(tester, 'שלום').right, moreOrLessEquals(drawn(tester, 'qq').right, epsilon: 1));
    expect(drawn(tester, 'טוב').left, moreOrLessEquals(drawn(tester, 'rr').left, epsilon: 1));
  });

  testWidgets('a box in a form has its name, empty and filled in', (tester) async {
    final handle = tester.ensureSemantics();
    final text = TextEditingController();
    addTearDown(text.dispose);
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: LabeledField(label: 'Password', controller: text),
        ),
      ),
    );
    String name() => tester.getSemantics(find.byType(EditableText)).label;
    expect(name(), 'Password');
    await tester.enterText(find.byType(EditableText), 'سر');
    await tester.pumpAndSettle();
    expect(name(), 'Password');
    handle.dispose();
  });

  testWidgets('a box follows what is written in it and keeps its name', (tester) async {
    final handle = tester.ensureSemantics();
    await begin(tester);
    await openTown(tester);
    final box = find.byType(EditableText);
    TextDirection? way() => tester.widget<EditableText>(box).textDirection;
    String name() => tester.getSemantics(box).label;
    expect(way(), isNull);
    expect(name(), 'Message Town Square');
    await tester.enterText(box, 'مرحبا!');
    // The hint fades out.
    await tester.pumpAndSettle();
    expect(way(), TextDirection.rtl);
    expect(name(), 'Message Town Square');
    await tester.enterText(box, '12:30 at noon');
    await tester.pumpAndSettle();
    expect(way(), TextDirection.ltr);
    await tester.enterText(box, '');
    await tester.pumpAndSettle();
    expect(way(), isNull);
    expect(name(), 'Message Town Square');
    handle.dispose();
  });

  testWidgets('an input method can be in the middle of a word', (tester) async {
    await begin(tester);
    await openTown(tester);
    await tester.showKeyboard(find.byType(TextField));
    void compose(String text, {int from = 0}) => tester.testTextInput.updateEditingValue(
      TextEditingValue(
        text: text,
        selection: .collapsed(offset: text.length),
        composing: TextRange(start: from, end: text.length),
      ),
    );
    TextEditingValue value() =>
        tester.state<EditableTextState>(find.byType(EditableText)).textEditingValue;

    // What is drawn around the box changes, and the word stays open.
    for (final text in ['に', 'にほ', 'にほん', '日本']) {
      compose(text);
      await tester.pump();
      expect(value().composing, TextRange(start: 0, end: text.length));
    }
    await tester.tap(find.byTooltip('Send'));
    await waitFor(tester, () => core.channels['town']!.last.source == '日本');
    expect(value(), TextEditingValue.empty.copyWith(selection: value().selection));

    // Someone is picked while their name is still being written.
    compose('你好 @be', from: 3);
    await tester.pump();
    await waitFor(tester, () => find.byType(SuggestionRow).evaluate().isNotEmpty);
    await tester.tap(find.byType(SuggestionRow).first);
    await tester.pump();
    expect(value().text, '你好 @bea ');
    expect(value().composing, TextRange.empty);
  });

  testWidgets('a new message is said as it is read', (tester) async {
    await begin(tester);
    await openTown(tester);
    List<(String, TextDirection)> heard() => [
      for (final one in tester.takeAnnouncements()) (one.message, one.textDirection),
    ];
    Future<void> comes(String text, String shown, {String type = '', String user = 'bea'}) async {
      server.say(user, 'town', text, type: type);
      await waitFor(tester, () => said(shown).evaluate().isNotEmpty);
      await tester.pump(const Duration(seconds: 5));
    }

    await comes('**Ready** for [review](https://example.com)', 'Ready for review');
    expect(heard(), [('Bea Ortiz: Ready for review', TextDirection.ltr)]);
    rust.hidePerson(userId: 'cyd', hidden: true);
    await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 100)));
    await comes('Not to be heard', 'Message from someone you hid', user: 'cyd');
    expect(heard(), [('Message from someone you hid.', TextDirection.ltr)]);
  });

  testWidgets('a new message is said on Android, which has no announcements', (tester) async {
    final handle = tester.ensureSemantics();
    tester.platformDispatcher.accessibilityFeaturesTestValue = const FakeAccessibilityFeatures(
      supportsAnnounce: false,
    );
    addTearDown(tester.platformDispatcher.clearAccessibilityFeaturesTestValue);
    await begin(tester);
    await openTown(tester);
    FinderBase<SemanticsNode> live(String text) => find.semantics.byPredicate(
      (node) => node.flagsCollection.isLiveRegion && node.label == text,
    );
    server.say('bea', 'town', 'Lunch?');
    await waitFor(tester, () => said('Lunch?').evaluate().isNotEmpty);
    await tester.pump(const Duration(seconds: 1));
    await tester.pump();
    expect(live('Bea Ortiz: Lunch?'), findsOne);
    expect(tester.takeAnnouncements(), isEmpty);
    await tester.pump(const Duration(seconds: 5));
    await tester.pump();
    expect(live('Bea Ortiz: Lunch?'), findsNothing);
    handle.dispose();
  });

  testWidgets('a message with links is read whole, and then its links', (tester) async {
    final handle = tester.ensureSemantics();
    await begin(tester);
    await openTown(tester);
    server.say('bea', 'town', 'See [the plan](https://example.com/plan) and ask @cyd today');
    await waitFor(tester, () => said('See the plan').evaluate().isNotEmpty);
    await tester.pumpAndSettle();
    final message = find.ancestor(of: said('See the plan'), matching: find.byType(Message));
    final node = tester.getSemantics(message);
    expect(node.label, endsWith('See the plan and ask @cyd today'));
    final inside = <String>[];
    void visit(SemanticsNode at) => at.visitChildren((child) {
      if (child.label.isNotEmpty) inside.add(child.label);
      visit(child);
      return true;
    });
    visit(node);
    expect(inside, ['the plan', '@cyd']);
    handle.dispose();
  });

  test('names and lines keep their order', () {
    expect(directionOf('12:30 שלום abc'), TextDirection.rtl);
    expect(directionOf('🎉 abc שלום'), TextDirection.ltr);
    expect(directionOf('12:30 🎉'), isNull);
    expect(isolated('Ada (2)'), 'Ada (2)');
    expect(isolated('עדה (2)'), '\u2068עדה (2)\u2069');
    expect(isolatedLine('You: Hello'), 'You: Hello');
    expect(isolatedLine('You: שלום!'), '\u2068You: \u2068שלום!\u2069\u2069');
  });

  test('digits of any keyboard are digits', () {
    String typed(String text) =>
        const DigitsFormatter().formatEditUpdate(.empty, TextEditingValue(text: text)).text;
    expect(typed('١٢٣ ۴۵۶'), '123456');
    expect(typed('１２a३'), '123');
  });
}
