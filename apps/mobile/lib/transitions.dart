import 'package:flutter/foundation.dart';
import 'package:flutter/semantics.dart';
import 'package:material_ui/material_ui.dart';

import 'core.dart';

/// A screen whose slide starts once it is built. Building takes longer than a
/// frame, and the slide would skip ahead by as much.
class BuiltFirstRoute({required super.builder}) extends MaterialPageRoute<void> {
  @override
  Simulation? createSimulation({required bool forward}) =>
      forward && !SemanticsBinding.instance.disableAnimations
      ? _AfterFirstFrame(transitionDuration)
      : null;
}

/// From 0 to 1 at an even pace, counted from the second frame.
class _AfterFirstFrame(final Duration _length) extends Simulation {
  double? _start;

  @override
  double x(double time) {
    if (time == 0) return 0;
    _start ??= time;
    return clampDouble(
      (time - _start!) * Duration.microsecondsPerSecond / _length.inMicroseconds,
      0,
      1,
    );
  }

  @override
  double dx(double time) => 0;

  @override
  bool isDone(double time) => x(time) == 1;
}

/// Holds back what Rust sends while one screen slides over another.
class Transitions(final MattyCore _core) extends NavigatorObserver {
  @override
  void didPush(Route<dynamic> route, Route<dynamic>? previousRoute) => _holdDuring(route);

  @override
  void didPop(Route<dynamic> route, Route<dynamic>? previousRoute) => _holdDuring(route);

  @override
  void didReplace({Route<dynamic>? newRoute, Route<dynamic>? oldRoute}) => _holdDuring(newRoute);

  @override
  void didStartUserGesture(Route<dynamic> route, Route<dynamic>? previousRoute) => _core.hold();

  @override
  void didStopUserGesture() => _core.release();

  void _holdDuring(Route<dynamic>? route) {
    if (route is! PageRoute || !(route.animation?.isAnimating ?? false)) return;
    final animation = route.animation!;
    var held = true;
    _core.hold();
    late final AnimationStatusListener onStatus;
    void release() {
      if (!held) return;
      held = false;
      animation.removeStatusListener(onStatus);
      _core.release();
    }

    onStatus = (status) {
      if (!status.isAnimating) release();
    };
    animation.addStatusListener(onStatus);
    // One that is taken away halfway never reports a last status.
    route.completed.whenComplete(release);
  }
}
