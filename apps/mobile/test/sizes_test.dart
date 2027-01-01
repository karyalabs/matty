import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';
import 'package:matty/files.dart';
import 'package:matty/form.dart';
import 'package:matty/parts.dart';
import 'package:matty/src/rust/api/rows.dart';
import 'package:matty/theme.dart';

void main() {
  // Flutter adds to both by itself, so a new version of it can move them.
  testWidgets('boxes and rows are as the scale says', (tester) async {
    final words = TextEditingController(text: 'Written');
    addTearDown(words.dispose);
    await tester.pumpWidget(
      MaterialApp(
        theme: mattyTheme(lightColors),
        home: Scaffold(
          body: Column(
            children: [
              LabeledField(label: 'Name', controller: words),
              ChoiceBox('Picked', hint: '', icon: LucideIcons.chevronDown, onTap: () {}),
              SwitchRow('One line', value: true, onChanged: (_) {}),
              SwitchRow('Two lines', about: 'More on it', value: true, onChanged: (_) {}),
            ],
          ),
        ),
      ),
    );
    expect(tester.getTopLeft(find.byType(EditableText)).dx, 12);
    expect(tester.getTopLeft(find.text('Picked')).dx, 12);
    expect(tester.getSize(find.byType(SwitchRow).first).height, 52);
    expect(tester.getSize(find.byType(SwitchRow).last).height, 60);
  });

  testWidgets('a picture takes the memory of what shows of it', (tester) async {
    tester.view.devicePixelRatio = 2;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(const SizedBox());
    final context = tester.element(find.byType(SizedBox));
    int width(int width, int height, [Size? most = onlyOne]) => (inMessage(
      context,
      Uint8List(0),
      ImageTile(fileId: 'f', name: 'f.png', width: width, height: height, animated: false),
      most,
    ) as ResizeImage).width!;
    // All 320 points across, at two pixels each.
    expect(width(1600, 1200), 640);
    // Cut off at the top and bottom, and at the sides.
    expect(width(600, 2400), 240);
    expect(width(1600, 900, amongOthers), (177 * 16 / 9 * 2).ceil());
    // A chart that shows whole.
    expect(width(5000, 1000), 640);
    // Nobody said how large it is, or how much room it gets.
    expect(width(0, 0), 1200);
    expect(width(1600, 1200, null), 1200);
  });
}
