import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:matty/src/rust/frb_generated.dart';

/// `RustLib.init` for tests: `flutter test` builds the library for this
/// computer but leaves it outside of any app, so it is loaded by its path.
/// There is no keychain either, so an empty one stands in, and no iPhone to
/// show notifications.
Future<void> loadRust() {
  FlutterSecureStorage.setMockInitialValues({});
  TestWidgetsFlutterBinding.ensureInitialized().defaultBinaryMessenger.setMockMethodCallHandler(
    const MethodChannel('matty/notifications'),
    (_) async => null,
  );
  final (system, file) = Platform.isMacOS
      ? ('macos', 'libmatty_mobile.dylib')
      : ('linux', 'libmatty_mobile.so');
  final library = ExternalLibrary.open(
    '${Directory.current.path}/build/native_assets/$system/$file',
  );
  return RustLib.init(externalLibrary: library);
}
