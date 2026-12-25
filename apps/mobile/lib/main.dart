import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:material_ui/material_ui.dart';

import 'core.dart';
import 'home.dart';
import 'integrations.dart';
import 'notifications.dart';
import 'sign_in.dart';
import 'src/rust/api/account.dart' as rust;
import 'src/rust/frb_generated.dart';
import 'theme.dart';
import 'transitions.dart';

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  await RustLib.init();
  runApp(Core(core: MattyCore()..start(), child: const MattyApp()));
}

class const MattyApp({super.key}) extends StatefulWidget {
  @override
  State<MattyApp> createState() => _MattyAppState();
}

class _MattyAppState extends State<MattyApp> {
  final _messenger = GlobalKey<ScaffoldMessengerState>();
  final _navigator = GlobalKey<NavigatorState>();
  late final _transitions = Transitions(_core);
  late final MattyCore _core;
  late final StreamSubscription<String> _failures;
  late final AppLifecycleListener _lifecycle;
  Notifications? _notifications;
  Stage? _stage;
  late int _workspace;

  @override
  void initState() {
    super.initState();
    _core = Core.read(context)
      ..addListener(_followStage)
      ..addListener(_openForm);
    _workspace = _core.workspace;
    // The phone closes connections while the app is away.
    _lifecycle = AppLifecycleListener(
      onHide: () => _core.visible = false,
      onShow: () {
        _core.visible = true;
        rust.resumed();
        _notifications?.resumed();
      },
    );
    if (defaultTargetPlatform == .iOS) {
      _notifications = Notifications(_core, _navigator)..start();
    }
    _failures = _core.failures.stream.listen(
      (message) => _messenger.currentState!
        ..hideCurrentSnackBar()
        ..showSnackBar(SnackBar(content: Text(message))),
    );
  }

  /// Signing out closes every screen that was open. What a snack bar says or
  /// offers is about the account it came up in, and goes when another opens.
  void _followStage() {
    if (_stage == .open && _core.stage != .open) {
      _navigator.currentState!.popUntil((route) => route.isFirst);
    }
    _stage = _core.stage;
    if (_workspace != _core.workspace) {
      _workspace = _core.workspace;
      _messenger.currentState?.clearSnackBars();
    }
  }

  bool _formOpen = false;

  /// A form opens over whatever is on screen. The next one shows in its place.
  Future<void> _openForm() async {
    final form = _core.form;
    if (form == null || _formOpen) return;
    _formOpen = true;
    await _navigator.currentState!.push(
      MaterialPageRoute<void>(fullscreenDialog: true, builder: (_) => FormScreen(form)),
    );
    _formOpen = false;
    // One that came while that one closed.
    if (mounted) unawaited(_openForm());
  }

  @override
  void dispose() {
    _core
      ..removeListener(_followStage)
      ..removeListener(_openForm);
    _lifecycle.dispose();
    _notifications?.dispose();
    _failures.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: _core.appearance,
    builder: (context, appearance, _) => MaterialApp(
      navigatorKey: _navigator,
      scaffoldMessengerKey: _messenger,
      navigatorObservers: [_transitions],
      title: 'Matty',
      debugShowCheckedModeBanner: false,
      theme: mattyTheme(lightColors),
      darkTheme: mattyTheme(darkColors),
      themeMode: appearance,
      home: const _Home(),
    ),
  );
}

/// The first screen: the account that is open, or signing in to one.
class const _Home() extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final core = Core.of(context);
    return switch (core.stage) {
      .starting => const Scaffold(),
      .signedOut => ServerScreen(again: core.accounts.current),
      // Another account starts over on Home.
      .open => Shell(key: ValueKey(core.accounts.open)),
    };
  }
}
