import 'package:material_ui/material_ui.dart';

import 'core.dart';
import 'home.dart';
import 'src/rust/frb_generated.dart';
import 'theme.dart';

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  await RustLib.init();
  runApp(Core(core: MattyCore()..openDemo(), child: const MattyApp()));
}

class const MattyApp({super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => MaterialApp(
    title: 'Matty',
    debugShowCheckedModeBanner: false,
    theme: mattyTheme(lightColors),
    darkTheme: mattyTheme(darkColors),
    home: const Shell(),
  );
}
