import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:matty/core.dart';
import 'package:matty/main.dart';
import 'package:matty/src/rust/api/rows.dart';

import 'rust.dart';

/// The whole app over the real Rust library and the demo workspace.
void main() {
  setUpAll(loadRust);

  testWidgets('a channel opens and takes a message', (tester) async {
    final core = MattyCore();
    addTearDown(core.dispose);
    await tester.runAsync(() async => core.openDemo());
    await tester.pumpWidget(Core(core: core, child: const MattyApp()));

    /// Rust answers on its own threads, so give them real time.
    Future<void> waitFor(bool Function() ready) async {
      for (var tries = 0; !ready() && tries < 200; tries++) {
        await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 50)));
        await tester.pump();
      }
      expect(ready(), isTrue);
    }

    await waitFor(() => core.sections.isNotEmpty);
    final channel = core.sections
        .expand((section) => section.channels)
        .firstWhere((channel) => channel.kind == ChannelKind.public);
    await tester.tap(find.text(channel.name).first);
    await tester.pumpAndSettle();
    await waitFor(() => core.channels[channel.id]?.isNotEmpty ?? false);

    await tester.enterText(find.byType(TextField), 'Hello from Dart :tada:');
    await tester.tap(find.byTooltip('Send'));
    await waitFor(() => find.text('Hello from Dart 🎉').evaluate().isNotEmpty);
  });
}
