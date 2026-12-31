import 'package:flutter_test/flutter_test.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';
import 'package:matty/form.dart';
import 'package:matty/parts.dart';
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
}
