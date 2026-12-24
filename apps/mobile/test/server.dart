import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:math';
import 'dart:typed_data';

/// A small stand-in for a Mattermost server: one team, a few channels, and
/// `ada`, whose password is `right`. It keeps what it is sent until it stops.
///
/// Run it with `dart test/server.dart` to sign in to it from a simulator
/// at `http://localhost:8066`. It asks `mfa` for the code 123456 as well.
Future<void> main() async {
  final server = await FakeServer.start(port: 8066, log: true);
  stdout.writeln('Sign in at ${server.address} as ada or mfa, password right');
}

class FakeServer._(final HttpServer _http, final bool _log) {
  static Future<FakeServer> start({int port = 0, bool log = false}) async {
    final server = FakeServer._(await HttpServer.bind(InternetAddress.loopbackIPv4, port), log);
    server._http.listen(server._answer);
    return server;
  }

  String get address => 'http://localhost:${_http.port}';

  final _sockets = <WebSocket>[];
  final _posts = <Map<String, Object?>>[
    for (final (index, (user, channel, text)) in const [
      ('bea', 'town', 'Welcome to the **new** workspace.'),
      ('cyd', 'town', 'Lunch is at one today.'),
      ('ada', 'town', 'See you there.'),
      ('bea', 'design', 'The new icons are ready for a look.'),
      ('cyd', 'dm', 'Do you have a minute?'),
    ].indexed)
      _post('post$index', user, channel, text, DateTime(2026, 12, 1, 9, index)),
    // Enough that they come in pages.
    for (var note = 1; note <= 200; note++)
      _post(
        'note$note',
        note.isEven ? 'bea' : 'cyd',
        'hiring',
        note == 60 ? 'The candidate we all liked can start in March.' : 'Note $note',
        DateTime(2026, 11, 1, 9).add(Duration(hours: note)),
      ),
    {
      ..._post('build', 'cyd', 'design', '', DateTime(2026, 12, 1, 10)),
      'props': {
        'attachments': [
          {
            'color': 'good',
            'pretext': 'Deploy to **staging** finished',
            'author_name': 'Build',
            'title': 'Build 1842',
            'title_link': 'https://example.com/1842',
            'text': 'All 1,284 tests passed.',
            'fields': [
              {'title': 'Branch', 'value': 'main'},
              {'title': 'Minutes', 'value': 4},
            ],
            'footer': 'Example CI',
          },
        ],
      },
    },
    {
      ..._post('plan', 'bea', 'design', 'The plan, for Monday.', DateTime(2026, 12, 1, 10, 9)),
      'file_ids': ['plan'],
      'metadata': {
        'files': [
          {
            'id': 'plan',
            'post_id': 'plan',
            'name': 'Launch plan.csv',
            'extension': 'csv',
            'size': 64,
            'mime_type': 'text/csv',
          },
        ],
      },
    },
  ];
  int _made = 0;

  static Map<String, Object?> _post(
    String id,
    String user,
    String channel,
    String text,
    DateTime at, {
    String root = '',
    Object? files,
  }) => {
    'id': id,
    'user_id': user,
    'channel_id': channel,
    'root_id': root,
    'message': text,
    'create_at': at.millisecondsSinceEpoch,
    'update_at': at.millisecondsSinceEpoch,
    'delete_at': 0,
    'type': '',
    'file_ids': ?files,
    'metadata': <String, Object?>{},
  };

  static const _users = {
    'ada': ('Ada', 'Lovelace'),
    'bea': ('Bea', 'Ortiz'),
    'cyd': ('Cyd', 'Moreau'),
  };

  static Map<String, Object?> _user(String id) => {
    'id': id,
    'username': id,
    'first_name': _users[id]!.$1,
    'last_name': _users[id]!.$2,
    'email': '$id@example.com',
    'roles': 'system_user',
    'locale': 'en',
    'create_at': 1,
    'update_at': 1,
    'delete_at': 0,
  };

  static const _channels = {
    'town': ('O', 'Town Square'),
    'design': ('O', 'Design'),
    'hiring': ('P', 'Hiring'),
    'dm': ('D', ''),
  };

  Map<String, Object?> _channel(String id) {
    final (kind, name) = _channels[id]!;
    final posts = _posts.where((post) => post['channel_id'] == id);
    return {
      'id': id,
      'team_id': kind == 'D' ? '' : 'team',
      'type': kind,
      'name': kind == 'D' ? 'ada__cyd' : id,
      'display_name': name,
      'last_post_at': posts.isEmpty ? 0 : posts.last['create_at'],
      'total_msg_count': posts.length,
      'total_msg_count_root': posts.length,
      'create_at': 1,
      'update_at': 1,
      'delete_at': 0,
    };
  }

  static List<Map<String, Object?>> _byTime(Iterable<Map<String, Object?>> posts) =>
      posts.toList()..sort((a, b) => (a['create_at']! as int).compareTo(b['create_at']! as int));

  Map<String, Object?> _list(Iterable<Map<String, Object?>> posts) => {
    'order': [for (final post in _byTime(posts).reversed) post['id']],
    'posts': {for (final post in posts) post['id']: post},
    'next_post_id': '',
    'prev_post_id': '',
  };

  /// Tells everyone connected, as a server does.
  void _tell(String event, Map<String, Object?> data, String channel) {
    for (final (index, socket) in _sockets.indexed) {
      socket.add(
        jsonEncode({
          'event': event,
          'data': data,
          'broadcast': {'channel_id': channel, 'team_id': '', 'user_id': ''},
          'seq': ++_seqs[index],
        }),
      );
    }
  }

  final _seqs = <int>[];

  Future<void> _answer(HttpRequest request) async {
    final path = request.uri.path.replaceFirst('/api/v4/', '');
    if (path == 'websocket') {
      final socket = await WebSocketTransformer.upgrade(request);
      _sockets.add(socket);
      _seqs.add(0);
      socket
        ..add(
          jsonEncode({
            'event': 'hello',
            'data': {'connection_id': 'one', 'server_version': '10.5.0'},
            'broadcast': <String, Object?>{},
            'seq': 0,
          }),
        )
        ..listen((message) {
          final asked = jsonDecode(message as String) as Map<String, Object?>;
          socket.add(jsonEncode({'status': 'OK', 'seq_reply': asked['seq']}));
        });
      return;
    }
    if (request.uri.path == '/oauth/gitlab/login') {
      // As the real page does once someone has signed in.
      final token = request.uri.queryParameters['desktop_token'];
      final link =
          'mattermost://localhost:${_http.port}/login/desktop'
          '?client_token=$token&server_token=handed';
      request.response
        ..headers.contentType = ContentType.html
        ..write('<p>Signed in.</p><script>window.location.href = "$link"</script>');
      return request.response.close().ignore();
    }
    if (path.startsWith('files')) return _file(request, path);
    final sent = await utf8.decodeStream(request);
    final body = sent.startsWith('{') || sent.startsWith('[') ? jsonDecode(sent) : null;
    final (status, answer) = _route(request, path, body);
    if (_log) stdout.writeln('$status ${request.method} ${request.uri}');
    request.response
      ..statusCode = status
      ..headers.contentType = ContentType.json
      ..write(jsonEncode(answer));
    await request.response.close();
  }

  /// Each file's name and contents, by id.
  final _files = <String, (String, List<int>)>{
    'plan': (
      'Launch plan.csv',
      utf8.encode('Step,Owner,Day\nIcons,Bea,Monday\nPage,Cyd,Tuesday\nLaunch,Ada,Friday\n'),
    ),
  };

  Future<void> _file(HttpRequest request, String path) async {
    final response = request.response;
    if (request.method == 'POST') {
      final parts = await request.fold(BytesBuilder(), (all, some) => all..add(some));
      // One character for each byte, so that text finds its way in them.
      final text = latin1.decode(parts.takeBytes());
      final name = RegExp('filename="([^"]+)"').firstMatch(text)!;
      final boundary = '\r\n--${request.headers.contentType!.parameters['boundary']}';
      final from = text.indexOf('\r\n\r\n', name.end) + 4;
      final id = 'file${_files.length}';
      _files[id] = (name[1]!, latin1.encode(text.substring(from, text.indexOf(boundary, from))));
      response
        ..statusCode = 201
        ..headers.contentType = ContentType.json
        ..write(
          jsonEncode({
            'file_infos': [_info(id)],
            'client_ids': <String>[],
          }),
        );
    } else {
      response.add(_files[path.split('/')[1]]!.$2);
    }
    if (_log) stdout.writeln('${response.statusCode} ${request.method} ${request.uri}');
    await response.close();
  }

  Map<String, Object?> _info(String id, [String post = '']) {
    final (name, bytes) = _files[id]!;
    final kind = name.split('.').last.toLowerCase();
    final picture = const ['png', 'jpg', 'jpeg', 'gif'].contains(kind);
    return {
      'id': id,
      'post_id': post,
      'name': name,
      'extension': kind,
      'size': bytes.length,
      'mime_type': picture ? 'image/$kind' : 'application/octet-stream',
      'width': picture ? 800 : 0,
      'height': picture ? 600 : 0,
      'has_preview_image': picture,
    };
  }

  (int, Object?) _route(HttpRequest request, String path, Object? body) {
    const done = {'status': 'OK'};
    (int, Object?) refused(int status, String id, String message) =>
        (status, {'id': id, 'message': message, 'status_code': status});

    if (body case {'login_id': final String login, 'password': final String password}) {
      if (password != 'right' || !const ['ada', 'mfa'].contains(login)) {
        return refused(401, 'api.user.login.invalid_credentials_email_username', 'Wrong.');
      }
      if (login == 'mfa' && body['token'] != '123456') {
        return refused(401, 'mfa.validate_token.authenticate.app_error', 'Invalid MFA token.');
      }
      request.response.headers.set('Token', 'secret');
      return (200, _user('ada'));
    }
    if (path == 'users/login/desktop_token') {
      if (body case {'token': 'handed'}) {
        request.response.headers.set('Token', 'secret');
        return (200, _user('ada'));
      }
      return refused(401, 'api.user.login_with_desktop_token.validate.app_error', 'No.');
    }
    final open = path == 'system/ping' || path == 'config/client' || path == 'license/client';
    if (!open && request.headers.value('Authorization') != 'Bearer secret') {
      return refused(401, 'api.context.session_expired.app_error', 'Sign in again.');
    }
    final parts = path.replaceFirst('users/ada/', 'users/me/').split('/');
    return switch ((request.method, parts)) {
      ('GET', ['system', 'ping']) => (200, done),
      ('GET', ['config', 'client']) => (
        200,
        {
          'Version': '10.5.0',
          'EnableSignInWithEmail': 'true',
          'EnableSignInWithUsername': 'true',
          'EnableSignUpWithGitLab': 'true',
          'CollapsedThreads': 'default_on',
          'SiteName': 'Example',
        },
      ),
      ('GET', ['license', 'client']) => (200, {'IsLicensed': 'false'}),
      ('GET', ['users', 'me']) => (200, _user('ada')),
      ('GET', ['users', 'me', 'preferences']) => (
        200,
        [
          {'user_id': 'ada', 'category': 'direct_channel_show', 'name': 'cyd', 'value': 'true'},
        ],
      ),
      ('GET', ['users', 'me', 'teams']) => (
        200,
        [
          {'id': 'team', 'name': 'example', 'display_name': 'Example', 'type': 'O'},
        ],
      ),
      ('GET', ['users', 'me', 'teams', 'team', 'channels']) => (
        200,
        [for (final id in _channels.keys) _channel(id)],
      ),
      ('GET', ['users', 'me', 'teams', 'team', 'channels', 'members']) => (
        200,
        [
          for (final id in _channels.keys)
            {
              'channel_id': id,
              'user_id': 'ada',
              'msg_count': id == 'design' ? 0 : 1 << 20,
              'msg_count_root': id == 'design' ? 0 : 1 << 20,
              'last_viewed_at': id == 'design' ? 1 : DateTime.now().millisecondsSinceEpoch,
              'notify_props': {'mark_unread': 'all'},
            },
        ],
      ),
      ('GET', ['users', 'me', 'teams', 'team', 'channels', 'categories']) => (
        200,
        {
          'categories': [
            {
              'id': 'channels',
              'team_id': 'team',
              'user_id': 'ada',
              'type': 'channels',
              'display_name': 'Channels',
              'channel_ids': ['town', 'design', 'hiring'],
            },
            {
              'id': 'direct',
              'team_id': 'team',
              'user_id': 'ada',
              'type': 'direct_messages',
              'display_name': 'Direct Messages',
              'channel_ids': ['dm'],
            },
          ],
          'order': ['channels', 'direct'],
        },
      ),
      ('GET', ['emoji']) => (200, const <Object>[]),
      ('GET', ['users']) => (200, [for (final id in _users.keys) _user(id)]),
      ('POST', ['users', 'ids']) => (
        200,
        [
          for (final id in body! as List)
            if (_users.containsKey(id)) _user(id as String),
        ],
      ),
      ('POST', ['users', 'status', 'ids']) => (
        200,
        [
          for (final id in body! as List)
            {'user_id': id, 'status': id == 'bea' ? 'online' : 'away'},
        ],
      ),
      ('GET', ['users', 'me', 'channels', final id, 'posts', 'unread']) ||
      (
        'GET',
        ['channels', final id, 'posts'],
      ) => (200, _page(_posts.where((post) => post['channel_id'] == id), request.uri)),
      ('GET', ['posts', final id]) when _posts.any((post) => post['id'] == id) => (
        200,
        _posts.firstWhere((post) => post['id'] == id),
      ),
      ('POST', ['teams', 'team', 'posts', 'search']) => (
        200,
        _list(
          _posts.where(
            (post) => (post['message']! as String).toLowerCase().contains(
              ((body! as Map<String, Object?>)['terms']! as String).toLowerCase(),
            ),
          ),
        ),
      ),
      ('PUT', ['users', 'me', 'preferences']) => () {
        for (final preference in (body! as List).cast<Map<String, Object?>>()) {
          if (preference['category'] == 'flagged_post') _saved.add(preference['name']! as String);
        }
        return (200, done);
      }(),
      ('POST', ['users', 'me', 'preferences', 'delete']) => () {
        for (final preference in (body! as List).cast<Map<String, Object?>>()) {
          _saved.remove(preference['name']);
        }
        return (200, done);
      }(),
      ('GET', ['users', 'me', 'posts', 'flagged']) => (
        200,
        _list(_posts.where((post) => _saved.contains(post['id']))),
      ),
      ('GET', ['channels', final id, 'stats']) => (
        200,
        {'channel_id': id, 'member_count': 3, 'pinnedpost_count': 0},
      ),
      ('GET', ['users', 'me', 'teams', 'team', 'threads']) => (
        200,
        {'total': 0, 'total_unread_threads': 0, 'total_unread_mentions': 0, 'threads': <Object?>[]},
      ),
      // Refused once, to try again.
      ('POST', ['posts'])
          when (body! as Map<String, Object?>)['message'] == 'Refused' && !_refused =>
        () {
          _refused = true;
          return refused(400, 'none', 'The server does not take this.');
        }(),
      ('POST', ['posts']) => (201, _write(body! as Map<String, Object?>)),
      ('PUT', ['posts', final id, 'patch']) => (
        200,
        _change(id, 'post_edited', {
          'message': (body! as Map<String, Object?>)['message'],
          'edit_at': DateTime.now().millisecondsSinceEpoch,
        }),
      ),
      ('DELETE', ['posts', final id]) => () {
        _change(id, 'post_deleted', {'delete_at': DateTime.now().millisecondsSinceEpoch});
        _posts.removeWhere((post) => post['id'] == id || post['root_id'] == id);
        return (200, done);
      }(),
      ('POST' || 'PUT' || 'DELETE', _) => (200, done),
      _ => refused(404, 'none', 'Nothing here.'),
    };
  }

  bool _refused = false;
  final _saved = <String>{};

  /// The part of [posts] a request asks for: a page of those before or after
  /// one, or of the newest.
  Map<String, Object?> _page(Iterable<Map<String, Object?>> posts, Uri uri) {
    final asked = uri.queryParameters;
    final size = int.parse(asked['per_page'] ?? '60');
    final all = _byTime(posts);
    int at(String? id) => all.indexWhere((post) => post['id'] == id);
    final (from, to) = switch (asked) {
      {'after': final id} => (at(id) + 1, at(id) + 1 + size),
      {'before': final id} => (at(id) - size, at(id)),
      _ => (all.length - size, all.length),
    };
    return {
      ..._list(all.sublist(max(from, 0), min(to, all.length))),
      'prev_post_id': from > 0 ? all[from - 1]['id'] : '',
      'next_post_id': to < all.length ? all[to]['id'] : '',
    };
  }

  Map<String, Object?> _change(String id, String event, Map<String, Object?> changes) {
    final post = _posts.firstWhere((post) => post['id'] == id)
      ..addAll(changes)
      ..['update_at'] = DateTime.now().millisecondsSinceEpoch;
    _tell(event, {'post': jsonEncode(post)}, post['channel_id']! as String);
    return post;
  }

  Map<String, Object?> _write(Map<String, Object?> sent) {
    final id = 'made${++_made}';
    final post = {
      ..._post(
        id,
        'ada',
        sent['channel_id']! as String,
        sent['message']! as String,
        DateTime.now(),
        root: sent['root_id'] as String? ?? '',
        files: sent['file_ids'],
      ),
      'pending_post_id': sent['pending_post_id'],
      'metadata': {
        'files': [
          for (final file in sent['file_ids'] as List? ?? const []) _info(file as String, id),
        ],
      },
    };
    _posts.add(post);
    _tell('posted', {'post': jsonEncode(post)}, post['channel_id']! as String);
    return post;
  }

  Future<void> stop() => _http.close(force: true);
}
