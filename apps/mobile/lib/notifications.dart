import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import 'accounts.dart';
import 'core.dart';
import 'links.dart';
import 'src/rust/api/account.dart' as account_api;
import 'src/rust/api/actions.dart' as rust;

/// What this phone calls itself to Apple, once it has.
typedef _Phone = ({String token, bool sandbox});

/// Notifications while the app is closed. Each server sends them to this phone
/// through Matty's plugin, and docs/notifications.md says how. The iPhone's
/// side of it is in AppDelegate.swift.
class Notifications(final MattyCore _core, final GlobalKey<NavigatorState> _navigator) {
  static const _channel = MethodChannel('matty/notifications');

  /// The accounts whose server was told about this phone, with the sessions
  /// they had then.
  final _told = <String>{};

  /// Those it did not work for, to try once more.
  final _again = <String>{};
  Future<_Phone?>? _phone;
  int _badge = -1;

  /// Who was on the phone when this last looked, once it has.
  Set<String>? _known;
  bool _on = true;

  void start() {
    _channel.setMethodCallHandler((call) async {
      if (call.method == 'tapped') unawaited(_open());
    });
    _core
      ..addListener(_follow)
      ..places.addListener(_quiet);
    unawaited(_open());
  }

  void dispose() {
    _channel.setMethodCallHandler(null);
    _core
      ..removeListener(_follow)
      ..places.removeListener(_quiet);
  }

  /// The app is on screen again. What arrived meanwhile is read here now.
  void resumed() {
    unawaited(_core.endSessions());
    _told.removeAll(_again);
    _again.clear();
    _badge = -1;
    _quiet();
    _follow();
  }

  void _follow() {
    if (_core.stage == .starting) return;
    final accounts = _core.accounts;
    final here = {for (final account in accounts.all) account.key};
    if (!setEquals(here, _known)) {
      _known = here;
      // The iPhone drops the notifications of everyone else, also those of
      // someone who left while the app was closing.
      unawaited(
        _channel.invokeMethod('accounts', {
          'keys': [...here],
        }),
      );
    }
    // Someone who signed out does not want to read on in the notifications. A
    // server that was not told keeps sending them, so then none are taken.
    final on = here.isNotEmpty && !accounts.isEnding;
    if (on != _on) {
      _on = on;
      _told.clear();
      _phone = null;
      if (!on) unawaited(_channel.invokeMethod('unregister'));
    }
    // The question to the user would come over the sign-in screens.
    if (on && _core.stage == .open && !_core.entering) {
      for (final account in accounts.all) {
        if (!account.expired && _told.add(account.account)) unawaited(_tell(account));
      }
    }
    // What waits is not known until the server says.
    final waiting = here.isEmpty ? 0 : _core.waiting;
    if (waiting == _badge || here.isNotEmpty && !_core.loaded) return;
    _badge = waiting;
    unawaited(_channel.invokeMethod('badge', {'count': waiting}));
  }

  /// Has the account's server send its notifications here. The user is asked
  /// only once there is a server that can.
  Future<void> _tell(SavedAccount account) async {
    final session = account.account;
    // Someone can sign out while the server or the user is still to answer.
    bool left() => !_on || !_core.accounts.all.contains(account);
    final can = await account_api.canNotify(account: session);
    if (left()) return;
    if (can == false) {
      // Perhaps only until the plugin has reached Apple, or an admin adds it.
      _again.add(session);
      return;
    }
    final phone = can == null ? null : await (_phone ??= _register());
    if (left()) return;
    if (phone != null) {
      final (:token, :sandbox) = phone;
      if (await account_api.notifyHere(account: session, token: token, sandbox: sandbox)) return;
    }
    // The next time the app is on screen, then.
    _phone = null;
    _again.add(session);
  }

  Future<_Phone?> _register() async =>
      switch (await _channel.invokeMapMethod<String, Object>('register')) {
        {'token': final String token, 'sandbox': final bool sandbox} => (
          token: token,
          sandbox: sandbox,
        ),
        _ => null,
      };

  /// Keeps the conversation on screen quiet, and takes its notifications away.
  void _quiet() {
    final place = _core.places.value.lastOrNull;
    unawaited(
      _channel.invokeMethod('showing', {
        if (place != null) ...{
          'account': ?_core.accounts.open,
          'channel': place.channel,
          'root': place.root,
        },
      }),
    );
  }

  /// Goes to the message whose notification was tapped, also when that is what
  /// opened the app.
  Future<void> _open() async {
    final tapped = await _channel.invokeMapMethod<String, Object>('tapped');
    if (tapped case {'account': final String key, 'post': final String post}) {
      await _core.until(() => _core.stage != .starting, const Duration(seconds: 15));
      final account = _core.accounts.all.where((account) => account.key == key).firstOrNull;
      if (account == null || account.expired) return;
      _navigator.currentState?.popUntil((route) => route.isFirst);
      if (_core.accounts.open != key) await _core.show(account);
      await _core.until(() => _core.sections.isNotEmpty, const Duration(seconds: 15));
      final context = _navigator.currentContext;
      if (context == null || !context.mounted || _core.accounts.open != key) return;
      await followLink(context, rust.linkTo(postId: post), disguise: null);
    }
  }
}
