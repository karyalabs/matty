import 'package:material_ui/material_ui.dart';

import 'core.dart';
import 'placeholder.dart';
import 'src/rust/frb_generated.dart';

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  await RustLib.init();
  runApp(Core(core: MattyCore()..openDemo(), child: const MattyApp()));
}

class MattyApp extends StatelessWidget {
  const MattyApp({super.key});

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      title: 'Matty',
      theme: ThemeData(brightness: Brightness.light),
      darkTheme: ThemeData(brightness: Brightness.dark),
      home: const PlaceholderHome(),
    );
  }
}
