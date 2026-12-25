import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

const _side = 59.0;
const _size = Size(852, 393);

/// Puts a phone with a camera in its screen on its side.
void putOnSide(WidgetTester tester) {
  const insets = FakeViewPadding(left: _side, right: _side, bottom: 21);
  tester.view
    ..physicalSize = _size
    ..devicePixelRatio = 1
    ..padding = insets
    ..viewPadding = insets;
  addTearDown(tester.view.reset);
}

/// Checks that nothing on [screen] is under the camera.
void expectClear(String screen) {
  final shown = find.byWidgetPredicate(
    (widget) => widget is Text || widget is Icon || widget is TextField,
  );
  expect(shown, findsAtLeast(3), reason: screen);
  for (final element in shown.evaluate()) {
    // A wide table or a row of chips scrolls sideways.
    if (Scrollable.maybeOf(element, axis: .horizontal) != null) continue;
    final box = element.renderObject! as RenderBox;
    final rect = box.localToGlobal(Offset.zero) & box.size;
    expect(rect.left, greaterThanOrEqualTo(_side), reason: '$screen: ${element.widget}');
    expect(
      rect.right,
      lessThanOrEqualTo(_size.width - _side),
      reason: '$screen: ${element.widget}',
    );
  }
}
