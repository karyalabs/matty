import 'dart:async';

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

class const MattyApp({super.key}) extends StatefulWidget {
  @override
  State<MattyApp> createState() => _MattyAppState();
}

class _MattyAppState extends State<MattyApp> {
  final _messenger = GlobalKey<ScaffoldMessengerState>();
  StreamSubscription<String>? _failures;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _failures ??= Core.of(context).failures.stream.listen(
      (message) => _messenger.currentState!
        ..hideCurrentSnackBar()
        ..showSnackBar(SnackBar(content: Text(message))),
    );
  }

  @override
  void dispose() {
    _failures?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => MaterialApp(
    scaffoldMessengerKey: _messenger,
    title: 'Matty',
    debugShowCheckedModeBanner: false,
    theme: mattyTheme(lightColors),
    darkTheme: mattyTheme(darkColors),
    home: const Shell(),
  );
}
