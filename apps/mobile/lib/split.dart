import 'dart:async';

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import 'conversation.dart';
import 'core.dart';
import 'parts.dart';
import 'src/rust/api/rows.dart';
import 'transitions.dart';

/// Whether there is room for a list and a conversation beside each other: on a
/// tablet, unless it gives the app a small part of its screen.
bool _fits(BuildContext context) {
  final size = MediaQuery.sizeOf(context);
  return size.shortestSide >= 600 && size.width >= 700;
}

/// The part of the screen for conversations, once there was room for two. When
/// the tablet turns and there no longer is, it lies over the list instead, so
/// that both keep their screens.
class Pane(final MattyCore _core) {
  final _navigator = GlobalKey<NavigatorState>();
  _BesideRoute? _route;

  /// Whether it shows a conversation.
  final _shows = ValueNotifier(false);

  /// Whether the list is under it, not beside it.
  final _covers = ValueNotifier(false);

  /// The channel that was opened here last.
  final open = ValueNotifier('');

  NavigatorState? get navigator => _navigator.currentState;

  /// Whether the list opened this here, also when another screen is over it.
  bool has(Place place) => (_route?.isActive ?? false) && _route!.place == place;

  /// Goes back to what the list opened here.
  void back() => navigator?.popUntil((route) => route is _BesideRoute || route.isFirst);

  /// Closes [channel], which the user is no longer in.
  void leave(ChannelRow channel) {
    if (open.value != channel.id) return;
    open.value = '';
    navigator?.popUntil((route) => route.isFirst);
  }

  /// Shows a conversation in place of the one that was here.
  void show(Place place, WidgetBuilder builder) {
    final route = _route = _BesideRoute(this, place, builder: builder);
    open.value = place.channel;
    navigator?.pushAndRemoveUntil(route, (route) => route.isFirst);
  }

  /// Where the list says something, when it is all there is to see.
  final _list = GlobalKey<ScaffoldMessengerState>();
  ScaffoldMessengerState? get listAlone =>
      _covers.value && !_shows.value ? _list.currentState : null;

  /// Android's back closes what is over the conversation, then what is over
  /// the list, and goes Home before it leaves the app. A conversation that
  /// covers the list closes too.
  void _goBack(NavigatorState? list) {
    final over = navigator?.canPop() ?? false;
    // A change to a message is given up before anything closes.
    if (over &&
        (_covers.value || !(_route?.isCurrent ?? false) || _route!.popDisposition == .doNotPop)) {
      navigator!.maybePop();
    } else if (list?.canPop() ?? false) {
      list!.maybePop();
    } else if (_core.tab != 0) {
      _core.showTab(0);
    } else {
      SystemNavigator.pop();
    }
  }
}

/// A conversation opened from the list beside it. There is nothing to go back
/// to, and it takes the place of the last one at once. Over the list it comes
/// and goes like any other.
class _BesideRoute(final Pane _pane, final Place place, {required super.builder})
    extends BuiltFirstRoute {
  bool get _covers => _pane._covers.value;

  @override
  Duration get transitionDuration => _covers ? super.transitionDuration : Duration.zero;

  @override
  Duration get reverseTransitionDuration =>
      _covers ? super.reverseTransitionDuration : Duration.zero;

  @override
  Simulation? createSimulation({required bool forward}) =>
      _covers ? super.createSimulation(forward: forward) : null;

  @override
  bool get popGestureEnabled => _covers && super.popGestureEnabled;

  @override
  bool get impliesAppBarDismissal => _covers;

  /// The way back comes or goes.
  void turned() {
    if (isActive) setState(() {});
  }
}

/// Follows whether the pane has a conversation. One that closes is there until
/// it is out of sight.
class _Follows(final Pane _pane) extends NavigatorObserver {
  void _look() {
    final shows = _pane._shows.value = navigator?.canPop() ?? false;
    if (!shows) _pane.open.value = '';
  }

  @override
  void didPush(Route<dynamic> route, Route<dynamic>? previousRoute) => _look();

  @override
  void didPop(Route<dynamic> route, Route<dynamic>? previousRoute) =>
      route is TransitionRoute ? unawaited(route.completed.whenComplete(_look)) : _look();

  @override
  void didRemove(Route<dynamic> route, Route<dynamic>? previousRoute) => _look();
}

/// On a tablet, [child] on the left with the screens it opens, and
/// conversations on the right. On a phone, only [child].
class const SideBySide({super.key, required final Widget child}) extends StatefulWidget {
  @override
  State<SideBySide> createState() => _SideBySideState();
}

class _SideBySideState extends State<SideBySide> {
  late final MattyCore _core;
  final _list = GlobalKey<NavigatorState>();

  /// Keeps the tabs as they are when the room changes.
  final _child = GlobalKey();

  /// Null until there is room for two.
  Pane? _pane;
  bool? _wide;

  @override
  void initState() {
    super.initState();
    _core = Core.read(context);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final wide = _fits(context);
    if (wide == _wide) return;
    final first = _wide == null;
    _wide = wide;
    if (_pane case final pane?) {
      pane._covers.value = !wide;
      return pane._route?.turned();
    }
    if (!wide) return;
    _core.pane = _pane = Pane(_core);
    if (!first) _move();
  }

  /// Opens the same conversation beside the list, now that there is room for
  /// it, unless something is open over it: that may hold what the user typed.
  void _move() {
    final place = _core.places.value.lastOrNull;
    if (place == null) return;
    final channel = _core.messages
        .followedBy(_core.sections.expand((section) => section.channels))
        .where((row) => row.id == place.channel)
        .firstOrNull;
    WidgetsBinding.instance.addPostFrameCallback((_) async {
      if (!mounted) return;
      final navigator = Navigator.of(context);
      Route<dynamic>? top;
      navigator.popUntil((route) {
        top = route;
        return true;
      });
      if (top is! BuiltFirstRoute) return;
      navigator.popUntil((route) => route.isFirst);
      // The one before closes first, and leaves its draft.
      await WidgetsBinding.instance.endOfFrame;
      if (mounted && channel != null) {
        // A thread opens as the thread it was.
        await openConversation(context, channel, rootId: place.root);
      }
    });
  }

  @override
  void dispose() {
    if (_pane != null && _core.pane == _pane) _core.pane = null;
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final child = KeyedSubtree(key: _child, child: widget.child);
    final pane = _pane;
    if (pane == null) return child;
    final wide = _wide!;
    final media = MediaQuery.of(context);
    final all = media.size.width;
    // Off the scale: as wide as a phone, so that every screen fits in it.
    final list = wide ? (all * .4).clamp(320.0, 375.0) : all;
    final beside = wide ? list + 1 : 0.0;
    return PopScope(
      canPop: false,
      onPopInvokedWithResult: (popped, _) {
        if (!popped) pane._goBack(_list.currentState);
      },
      child: ValueListenableBuilder(
        valueListenable: pane._shows,
        builder: (context, shows, right) => Stack(
          children: [
            PositionedDirectional(
              start: 0,
              top: 0,
              bottom: 0,
              width: list,
              child: _Covered(
                !wide && shows,
                child: MediaQuery(
                  data: media
                      .removePadding(removeRight: wide)
                      .copyWith(size: Size(list, media.size.height)),
                  // What it says shows on its own side.
                  child: ScaffoldMessenger(key: pane._list, child: _Screens(_list, child, _core)),
                ),
              ),
            ),
            PositionedDirectional(
              start: list,
              top: 0,
              bottom: 0,
              width: 1,
              child: VerticalDivider(width: 1, color: ColorScheme.of(context).outlineVariant),
            ),
            PositionedDirectional(
              start: beside,
              top: 0,
              bottom: 0,
              width: all - beside,
              child: Offstage(offstage: !wide && !shows, child: right),
            ),
          ],
        ),
        child: MediaQuery(
          data: media
              .removePadding(removeLeft: wide)
              .copyWith(size: Size(all - beside, media.size.height)),
          child: _Screens(pane._navigator, _Nothing(pane), _core, pane: pane),
        ),
      ),
    );
  }
}

/// Leaves [child] as it is while something [covers] it.
class const _Covered(final bool covers, {required final Widget child}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ExcludeSemantics(
    excluding: covers,
    child: ExcludeFocus(
      excluding: covers,
      child: TickerMode(enabled: !covers, child: child),
    ),
  );
}

/// Screens over each other on one side.
class const _Screens(
  final GlobalKey<NavigatorState> navigator,
  final Widget first,
  final MattyCore core, {
  final Pane? pane,
}) extends StatefulWidget {
  @override
  State<_Screens> createState() => _ScreensState();
}

class _ScreensState extends State<_Screens> {
  late final _observers = [
    Transitions(widget.core),
    if (widget.pane case final pane?) _Follows(pane),
  ];

  /// A route hides what was drawn before it from a screen reader, which would
  /// be the other side as well.
  @override
  Widget build(BuildContext context) => Semantics(
    container: true,
    child: ClipRect(
      child: Navigator(
        key: widget.navigator,
        observers: _observers,
        onGenerateRoute: (_) => MaterialPageRoute<void>(builder: (_) => widget.first),
      ),
    ),
  );
}

/// Before a conversation is open. Over the list, that shows through it.
class const _Nothing(final Pane _pane) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: _pane._covers,
    builder: (context, covers, _) => covers
        ? const SizedBox.shrink()
        : const Scaffold(body: Center(child: EmptyNote('Pick a conversation to read it here.'))),
  );
}

/// Marks the row of the conversation that is open beside the list.
class const OpenBeside(final ChannelRow channel, {super.key, required final Widget child})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final pane = Core.read(context).pane;
    if (pane == null) return child;
    return ValueListenableBuilder(
      valueListenable: pane.open,
      builder: (context, id, child) {
        final open = id == channel.id;
        return Semantics(
          selected: open,
          child: Ink(color: open ? ColorScheme.of(context).surfaceContainer : null, child: child),
        );
      },
      child: child,
    );
  }
}
