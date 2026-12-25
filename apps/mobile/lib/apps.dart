import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';
import 'package:url_launcher/url_launcher.dart';

import 'core.dart';
import 'form.dart';
import 'parts.dart';
import 'src/rust/api/rows.dart';
import 'src/rust/api/you.dart' as rust;

/// The apps the user let act for them.
class const AppsScreen({super.key}) extends StatefulWidget {
  @override
  State<AppsScreen> createState() => _AppsScreenState();
}

class _AppsScreenState extends State<AppsScreen> with Waits {
  @override
  void initState() {
    super.initState();
    rust.loadApps();
  }

  Future<void> _deauthorize(AuthorizedApp app) async {
    final sure = await confirm(
      context,
      title: 'Remove access for ${app.name}?',
      text: 'It can no longer act for you, unless you authorize it again.',
      action: 'Remove access',
    );
    if (sure) rust.deauthorizeApp(id: app.id);
  }

  void _show(AuthorizedApp app) => showModalBottomSheet<void>(
    context: context,
    useSafeArea: true,
    isScrollControlled: true,
    sheetAnimationStyle: MediaQuery.reduceMotionOf(context) ? .noAnimation : null,
    builder: (sheet) => SafeArea(
      child: SingleChildScrollView(
        child: Column(
          mainAxisSize: .min,
          children: [
            const SheetHandle(),
            ListTile(
              title: Text(app.name),
              subtitle: app.description.isEmpty ? null : Text(app.description),
            ),
            const Divider(),
            if (app.homepage case final homepage?)
              SheetAction(
                LucideIcons.externalLink,
                'Open its website',
                onTap: () {
                  Navigator.pop(sheet);
                  launchUrl(.parse(homepage), mode: .externalApplication);
                },
              ),
            SheetAction(
              LucideIcons.ban,
              'Remove access',
              danger: true,
              onTap: () {
                Navigator.pop(sheet);
                _deauthorize(app);
              },
            ),
          ],
        ),
      ),
    ),
  );

  @override
  Widget build(BuildContext context) {
    final apps = Core.of(context).apps;
    return Screen(
      appBar: AppBar(
        titleSpacing: 0,
        title: const Text('Authorized apps'),
        bottom: const BarLine(),
      ),
      body: apps == null
          ? waiting()
          : ListView(
              padding: const .only(bottom: 16),
              children: [
                const Padding(
                  padding: .all(16),
                  child: Note('Apps you let act for you through your account.'),
                ),
                if (apps.isEmpty) const EmptyNote('You haven’t authorized any apps.'),
                for (final app in apps)
                  SettingRow(LucideIcons.blocks, app.name, onTap: () => _show(app)),
              ],
            ),
    );
  }
}
