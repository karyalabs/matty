import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:path_provider/path_provider.dart';

import 'src/rust/api/account.dart' as rust;

/// Where sessions and settings are kept. It is not in backups of the phone.
const keychain = FlutterSecureStorage(
  iOptions: IOSOptions(accessibility: .first_unlock_this_device),
);

/// The app's folders for its data and for what it can load again.
Future<(Directory, Directory)> appFolders() =>
    (getApplicationSupportDirectory(), getApplicationCacheDirectory()).wait;

/// Someone's account on one server.
class SavedAccount(
  /// What opens it, with its session.
  var String account,
  final rust.AccountInfo info, {

  /// The team shown last.
  var String team = '',

  /// The server ended the session, so the user has to sign in again.
  var bool expired = false,
}) {
  String get key => info.key;
}

/// The accounts on this phone, in the order they were added.
class Accounts {
  /// Stands for the made-up demo workspace in [open].
  static const demo = 'demo';

  static const _name = 'accounts';

  List<SavedAccount> all = const [];

  /// The key of the one shown.
  String? open;

  SavedAccount? get current => all.where((account) => account.key == open).firstOrNull;

  Future<void> load() async {
    Object? kept;
    try {
      kept = jsonDecode(await keychain.read(key: _name) ?? '{}');
    } on PlatformException {
      // Android cannot read what it kept after some restores and updates.
    } on FormatException {
      // Nor can anyone read this.
    }
    if (kept case {'open': final String last}) open = last;
    if (kept case {'accounts': final List<Object?> accounts}) {
      all = [
        for (final kept in accounts)
          if (kept case {
            'account': final String account,
            'team': final String team,
            'expired': final bool expired,
          })
            if (rust.accountInfo(account: account) case final info?)
              SavedAccount(account, info, team: team, expired: expired),
      ];
    }
    await _finishLeaving();
  }

  /// Whether the phone kept it.
  Future<bool> save() async {
    final accounts = [
      for (final SavedAccount(:account, :team, :expired) in all)
        {'account': account, 'team': team, 'expired': expired},
    ];
    try {
      await keychain.write(key: _name, value: jsonEncode({'open': open, 'accounts': accounts}));
      return true;
    } on PlatformException {
      return false;
    }
  }

  /// Adds an account someone just signed in to, or its new session.
  Future<SavedAccount> add(String account) async {
    final info = rust.accountInfo(account: account)!;
    final mark = await _mark(info.key);
    if (mark.existsSync()) await mark.delete();
    final known = all.where((other) => other.key == info.key).firstOrNull;
    if (known == null) {
      final added = SavedAccount(account, info);
      all = [...all, added];
      return added;
    }
    return known
      ..account = account
      ..expired = false;
  }

  /// Takes an account off the phone. What it kept there is deleted by whoever
  /// ends the session, or else when the app starts next.
  Future<void> remove(SavedAccount account) async {
    all = [...all.where((other) => other != account)];
    // First, so closing the app before the server answers does not undo it.
    try {
      await (await _mark(account.key)).create(recursive: true);
    } on FileSystemException {
      // A full phone does not keep anyone signed in.
    }
    await save();
  }

  /// A file that is there from signing out until the app starts next or
  /// someone signs in again. While it is, the session is not opened, even one
  /// the keychain would not let go of.
  static Future<File> _mark(String key) async => File('${(await appFolders()).$1.path}/left/$key');

  Future<void> _finishLeaving() async {
    final (files, cache) = await appFolders();
    // iPhone keeps the keychain when an app is deleted. Whoever installs it
    // again expects to start over.
    if (all.isNotEmpty && !Directory('${files.path}/accounts').existsSync()) {
      all = const [];
      await save();
    }
    final left = Directory('${files.path}/left');
    if (!left.existsSync()) return;
    for (final mark in left.listSync().whereType<File>()) {
      final key = mark.uri.pathSegments.last;
      all = [...all.where((account) => account.key != key)];
      final gone = await rust.forgetAccount(key: key, files: files.path, cache: cache.path);
      if (await save() && gone) await mark.delete();
    }
  }
}
