import 'package:flutter_rust_bridge_hooks/flutter_rust_bridge_hooks.dart';

/// Flutter runs this before every build: it compiles `crates/matty-mobile`
/// for the phone and puts the library in the app.
void main(List<String> args) async {
  await build(args, (input, output) async {
    // Flutter links only release builds, so a debug run gets a debug build of
    // the Rust code, which is much quicker to rebuild after an edit.
    await FlutterRustBridgeNativeAssetsBuilder(
      cratePath: '../../crates/matty-mobile',
      buildMode: input.config.linkingEnabled
          ? FlutterRustBridgeBuildMode.release
          : FlutterRustBridgeBuildMode.debug,
    ).run(input: input, output: output);
  });
}
