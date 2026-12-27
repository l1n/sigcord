// Settings → Privacy & Safety (docs/design/app-lock.md): App lock, hiding
// sigcord, the incognito keyboard. The rows, what they say and which of them
// this phone has are core's (Pure.appLockPage), as is what a switch asks for
// first; this draws them.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'app_lock.dart';
import 'pure.dart';
import 'row_sheet.dart';
import 'store.dart' show Json;
import 'theme.dart';

Future<void> showPrivacy(BuildContext context) => Navigator.of(context).push(MaterialPageRoute(builder: (_) => const PrivacyPage()));

/// Its row in Settings.
class PrivacyTile extends StatelessWidget {
  const PrivacyTile({super.key, required this.onTap});
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final page = Pure.appLockPage();
    return ListTile(
      key: const ValueKey('privacy'),
      leading: const Icon(Icons.lock_outline_rounded),
      title: Text(page['title'] as String),
      subtitle: Text(page['about'] as String),
      onTap: onTap,
    );
  }
}

class PrivacyPage extends StatelessWidget {
  const PrivacyPage({super.key, this.lock});

  /// The app's, unless a test gives its own.
  final AppLock? lock;

  @override
  Widget build(BuildContext context) {
    final l = lock ?? AppLock.instance;
    return ListenableBuilder(
      listenable: l,
      builder: (context, _) {
        final page = Pure.appLockPage();
        final rows = page['lock'] as Json?;
        return Scaffold(
          appBar: AppBar(title: Text(page['title'] as String)),
          body: ListView(children: [
            if (page['no_lock'] case final String why)
              Padding(padding: const EdgeInsets.all(16), child: Text(why, style: TextStyle(color: Palette.muted))),
            if (rows != null) ...[
              _row(l, rows['switch'] as Json, 'on', Icons.lock_outline_rounded),
              if (l.on) ...[
                ListTile(
                  key: const ValueKey('privacy-after'),
                  leading: const Icon(Icons.timer_outlined),
                  title: Text(rows['after_title'] as String),
                  subtitle: Text('${rows['after_label']}. ${rows['after_note']}'),
                  onTap: () => _pickAfter(context, l, rows),
                ),
                ListTile(
                  key: const ValueKey('privacy-now'),
                  leading: const Icon(Icons.phonelink_lock_rounded),
                  title: Text(rows['now'] as String),
                  onTap: () => l.tell(const {'do': 'lock'}),
                ),
              ],
              const Divider(),
            ],
            if (page['hide'] case final Json hide) _row(l, hide, 'hide', Icons.visibility_off_outlined),
            if (page['incognito'] case final Json incognito) _row(l, incognito, 'incognito', Icons.keyboard_outlined),
          ]),
        );
      },
    );
  }

  Widget _row(AppLock l, Json row, String what, IconData icon) => SwitchListTile(
        key: ValueKey('privacy-$what'),
        secondary: Icon(icon),
        title: Text(row['title'] as String),
        subtitle: Text(row['note'] as String),
        value: row['on'] == true,
        onChanged: row['enabled'] == true ? (on) => l.tell({'do': 'set', what: on}) : null,
      );

  Future<void> _pickAfter(BuildContext context, AppLock l, Json rows) async {
    final secs = await showRows<int>(context, (ctx) => [
      for (final c in (rows['after'] as List).cast<Json>())
        ListTile(
          title: Text(c['label'] as String),
          trailing: c['secs'] == l.view['after'] ? Icon(Icons.check_rounded, color: Palette.accent) : null,
          selected: c['secs'] == l.view['after'],
          onTap: () => Navigator.pop(ctx, c['secs'] as int),
        ),
    ]);
    if (secs != null) l.tell({'do': 'set', 'after': secs});
  }
}
