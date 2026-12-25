import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_web_auth_2/flutter_web_auth_2.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';
import 'package:url_launcher/url_launcher.dart';

import 'accounts.dart';
import 'core.dart';
import 'form.dart';
import 'parts.dart';
import 'src/rust/api/account.dart' as rust;

void _push(BuildContext context, Widget screen) =>
    Navigator.push(context, MaterialPageRoute<void>(builder: (_) => screen));

/// Asks for the server's address, the first thing anyone sees. [again] is the
/// account whose session ended. When [adding], another account stays open.
class const ServerScreen({super.key, final SavedAccount? again, final bool adding = false})
    extends StatefulWidget {
  @override
  State<ServerScreen> createState() => _ServerScreenState();
}

class _ServerScreenState extends State<ServerScreen> with _Asks {
  late final _address = TextEditingController(text: widget.again?.info.address);

  @override
  void dispose() {
    _address.dispose();
    super.dispose();
  }

  Future<void> _continue() => ask(() async {
    final answer = await rust.checkServer(address: _address.text);
    if (!mounted) return;
    switch (answer) {
      case rust.ServerAnswer_Found(:final server):
        _push(context, SignInScreen(server));
      case rust.ServerAnswer_Failed(:final message):
        problem = message;
    }
  });

  @override
  Widget build(BuildContext context) {
    final core = Core.of(context);
    return _Form(
      title: widget.adding && widget.again == null ? 'Add a server' : 'Connect to Mattermost',
      note: widget.again == null
          ? 'Enter the address your team uses in a browser.'
          : 'Your session ended. Sign in again to go on.',
      children: [
        LabeledField(
          label: 'Server address',
          hint: 'chat.example.com',
          controller: _address,
          problem: problem,
          keyboard: .url,
          autofill: const [AutofillHints.url],
          action: .go,
          onSubmitted: _continue,
        ),
        MainButton('Continue', busy: busy, onPressed: _continue),
        if (!widget.adding)
          if (core.accounts.all.isEmpty)
            TextButton(onPressed: busy ? null : core.openDemo, child: const Text('Try the demo'))
          else
            for (final account in core.accounts.all)
              if (!account.expired)
                TextButton(
                  onPressed: busy ? null : () => core.show(account),
                  child: Text('Go to ${account.info.host}'),
                ),
      ],
    );
  }
}

/// The ways one server lets people sign in.
class const SignInScreen(final rust.ServerInfo server, {super.key}) extends StatefulWidget {
  @override
  State<SignInScreen> createState() => _SignInScreenState();
}

class _SignInScreenState extends State<SignInScreen> with _Asks {
  final _login = TextEditingController();
  final _password = TextEditingController();
  bool _shown = false;
  bool _wrong = false;

  /// The user picked the company's directory.
  bool _picked = false;

  rust.ServerInfo get _server => widget.server;

  /// The password is one of the company's directory.
  bool get _ldap => _server.ldap && (!_server.password || _picked);

  @override
  void dispose() {
    _login.dispose();
    _password.dispose();
    super.dispose();
  }

  Future<rust.SignInAnswer> _signIn(String code) => rust.signIn(
    server: _server,
    ldap: _ldap,
    login: _login.text,
    password: _password.text,
    code: code,
  );

  Future<void> _withPassword() async {
    if (_login.text.trim().isEmpty || _password.text.isEmpty) {
      setState(() => problem = 'Fill in both to sign in.');
      return;
    }
    await _take(() => _signIn(''));
  }

  Future<void> _inBrowser(String id) => _take(() async {
    final started = rust.startBrowser(server: _server, id: id);
    final String opened;
    try {
      opened = await FlutterWebAuth2.authenticate(
        url: started.url,
        callbackUrlScheme: started.scheme,
      );
    } on PlatformException catch (error) {
      if (error.code == 'CANCELED') return null;
      return const .failed(message: 'The sign-in page did not open. Try again.');
    }
    return rust.finishBrowser(server: _server, started: started, opened: opened);
  });

  Future<void> _take(Future<rust.SignInAnswer?> Function() signIn) => ask(() async {
    _wrong = false;
    final answer = await signIn();
    if (!mounted) return;
    switch (answer) {
      case rust.SignInAnswer_Done(:final account):
        TextInput.finishAutofillContext();
        await _enter(context, account);
      case rust.SignInAnswer_NeedsCode():
        _push(context, CodeScreen(_server, onCode: _signIn));
      case rust.SignInAnswer_WrongPassword(:final message):
        _wrong = true;
        problem = message;
      case rust.SignInAnswer_Failed(:final message):
        problem = message;
      case null:
    }
  });

  @override
  Widget build(BuildContext context) => _Form(
    title: 'Sign in',
    note: _server.host,
    children: [
      if (_server.password || _server.ldap) ...[
        if (_server.password && _server.ldap)
          ChoiceBar(
            _picked,
            choices: const {false: 'Email', true: 'AD/LDAP'},
            onChanged: (picked) => setState(() {
              _picked = picked;
              problem = null;
            }),
          ),
        LabeledField(
          label: _ldap ? 'AD/LDAP username' : 'Email or username',
          controller: _login,
          keyboard: .emailAddress,
          autofill: const [AutofillHints.username],
          action: .next,
        ),
        LabeledField(
          label: 'Password',
          controller: _password,
          problem: _wrong ? problem : null,
          hidden: !_shown,
          autofill: const [AutofillHints.password],
          action: .go,
          onSubmitted: _withPassword,
          end: IconButton(
            tooltip: _shown ? 'Hide password' : 'Show password',
            onPressed: () => setState(() => _shown = !_shown),
            icon: Icon(_shown ? LucideIcons.eyeOff : LucideIcons.eye, size: 20),
          ),
        ),
        if (problem case final problem? when !_wrong) Problem(problem),
        MainButton('Sign in', busy: busy, onPressed: _withPassword),
      ] else if (problem case final problem?)
        Problem(problem),
      for (final choice in _server.browser)
        OutlinedButton(
          onPressed: busy ? null : () => _inBrowser(choice.id),
          child: Text('Continue with ${choice.name}', textAlign: .center),
        ),
      Column(
        children: [
          if (_server.forgotPassword case final page? when !_ldap)
            TextButton(
              onPressed: () => launchUrl(.parse(page)),
              child: const Text('Forgot your password?', textAlign: .center),
            ),
          TextButton(
            onPressed: busy ? null : () => _push(context, TokenScreen(_server)),
            child: const Text('Use a personal access token', textAlign: .center),
          ),
          if (_server.signUp case final page?)
            TextButton(
              onPressed: () => launchUrl(.parse(page)),
              child: const Text('Create an account', textAlign: .center),
            ),
        ],
      ),
    ],
  );
}

/// Asks for the code from an authenticator app.
class const CodeScreen(
  final rust.ServerInfo server, {
  super.key,
  required final Future<rust.SignInAnswer> Function(String code) onCode,
}) extends StatefulWidget {
  @override
  State<CodeScreen> createState() => _CodeScreenState();
}

class _CodeScreenState extends State<CodeScreen> with _Asks {
  final _code = TextEditingController();

  @override
  void dispose() {
    _code.dispose();
    super.dispose();
  }

  Future<void> _verify() => ask(() async {
    if (_code.text.length < 6) {
      problem = 'Enter the 6-digit code from your authenticator app.';
      return;
    }
    final answer = await widget.onCode(_code.text);
    if (!mounted) return;
    switch (answer) {
      case rust.SignInAnswer_Done(:final account):
        await _enter(context, account);
      case rust.SignInAnswer_NeedsCode():
        _code.clear();
        problem = 'That code is not right. Enter the one your app shows now.';
      case rust.SignInAnswer_WrongPassword(:final message) ||
          rust.SignInAnswer_Failed(:final message):
        problem = message;
    }
  });

  @override
  Widget build(BuildContext context) => _Form(
    title: 'Enter your code',
    note: 'Open your authenticator app and enter the code it shows for ${widget.server.host}.',
    children: [
      LabeledField(
        label: 'Authentication code',
        controller: _code,
        problem: problem,
        keyboard: .number,
        autofill: const [AutofillHints.oneTimeCode],
        digits: 6,
        autofocus: true,
        action: .go,
        onSubmitted: _verify,
      ),
      MainButton('Verify', busy: busy, onPressed: _verify),
    ],
  );
}

/// Signs in with a token made in Mattermost's own settings.
class const TokenScreen(final rust.ServerInfo server, {super.key}) extends StatefulWidget {
  @override
  State<TokenScreen> createState() => _TokenScreenState();
}

class _TokenScreenState extends State<TokenScreen> with _Asks {
  final _token = TextEditingController();

  @override
  void dispose() {
    _token.dispose();
    super.dispose();
  }

  Future<void> _signIn() => ask(() async {
    if (_token.text.trim().isEmpty) {
      problem = 'Paste a personal access token.';
      return;
    }
    final answer = await rust.signInWithToken(server: widget.server, token: _token.text);
    if (!mounted) return;
    switch (answer) {
      case rust.SignInAnswer_Done(:final account):
        await _enter(context, account);
      case rust.SignInAnswer_WrongPassword(:final message) ||
          rust.SignInAnswer_Failed(:final message):
        problem = message;
      case rust.SignInAnswer_NeedsCode():
        problem = 'The server asked for a code, which a token does not have.';
    }
  });

  @override
  Widget build(BuildContext context) => _Form(
    title: 'Use an access token',
    note: 'In Mattermost, it is under Profile, Security, Personal Access Tokens.',
    children: [
      LabeledField(
        label: 'Personal access token',
        controller: _token,
        problem: problem,
        hidden: true,
        autofocus: true,
        action: .go,
        onSubmitted: _signIn,
      ),
      MainButton('Sign in', busy: busy, onPressed: _signIn),
    ],
  );
}

/// Opens the account behind the sign-in screens, then closes them, so it is
/// complete when it shows.
Future<void> _enter(BuildContext context, String account) async {
  final navigator = Navigator.of(context);
  await Core.read(context).openAccount(account);
  navigator.popUntil((route) => route.isFirst);
}

/// Signs out, once the user is sure.
Future<void> signOut(BuildContext context, {VoidCallback? onSure}) async {
  final core = Core.read(context);
  final sure = await confirm(
    context,
    title: 'Sign out?',
    text: 'Drafts and messages that were not sent are deleted from this phone.',
    action: 'Sign out',
  );
  if (!sure || !context.mounted) return;
  onSure?.call();
  await core.signOut();
}

/// The row that signs out.
class const SignOutRow({super.key}) extends StatefulWidget {
  @override
  State<SignOutRow> createState() => _SignOutRowState();
}

class _SignOutRowState extends State<SignOutRow> {
  bool _busy = false;

  Future<void> _signOut() async {
    await signOut(context, onSure: () => setState(() => _busy = true));
    if (mounted) setState(() => _busy = false);
  }

  @override
  Widget build(BuildContext context) {
    final color = ColorScheme.of(context).error;
    return ListTile(
      enabled: !_busy,
      onTap: _signOut,
      minLeadingWidth: 20,
      leading: Icon(LucideIcons.logOut, size: 20, color: color),
      title: Text(_busy ? 'Signing out…' : 'Sign out'),
      textColor: color,
    );
  }
}

/// Something asked of the server: whether it is still answering, and what was
/// wrong with the answer.
mixin _Asks<T extends StatefulWidget> on State<T> {
  bool busy = false;
  String? problem;

  Future<void> ask(Future<void> Function() request) async {
    if (busy) return;
    setState(() {
      busy = true;
      problem = null;
    });
    await request();
    if (mounted) setState(() => busy = false);
  }
}

/// A screen with a few fields and one main button.
class const _Form({
  required final String title,
  required final String note,
  required final List<Widget> children,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final text = TextTheme.of(context);
    return Scaffold(
      appBar: AppBar(),
      body: Align(
        alignment: .topCenter,
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 480),
          child: AutofillGroup(
            child: ListView(
              keyboardDismissBehavior: .onDrag,
              padding: const .fromLTRB(16, 16, 16, 32),
              children: [
                Column(
                  crossAxisAlignment: .stretch,
                  spacing: 16,
                  children: [
                    Semantics(
                      container: true,
                      header: true,
                      child: Column(
                        crossAxisAlignment: .start,
                        spacing: 4,
                        children: [
                          Text(title, style: text.headlineMedium),
                          Text(
                            note,
                            style: text.bodyLarge!.copyWith(
                              color: ColorScheme.of(context).onSurfaceVariant,
                            ),
                          ),
                        ],
                      ),
                    ),
                    ...children,
                  ],
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
