// sigcord has moved: from the old Android package
// (org.signalguilds.signal_guilds, signed with the Mac's debug key) to
// app.sigcord, signed with sigcord's own release key. To Android that's
// another app, which installs beside the old one. So the old app walks
// people over: back up, install the new app, open it with the backup. The
// new app links, restores, and tells the old one, which stops for good and
// only says where sigcord went. See docs/design/updates.md, "The move",
// and Move.kt.

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'background.dart' show NativeBackground;
import 'backups.dart' show BackupMade;
import 'main.dart' show appNavigator;
import 'scheduled_alarms.dart';
import 'store.dart' show GuildStore, Json;
import 'theme.dart';
import 'updates.dart';

/// The old app, its account open: once the move is done (the new app has
/// restored, or the person says so), stop (main.dart calls this).
void watchForMove(GuildStore store) {
  var done = false;
  void check() {
    if (done || !store.updates.moved) return;
    done = true;
    unawaited(stopHere(store));
  }

  store.updates.addListener(check);
}

/// This copy has moved: only where sigcord went is shown, and the account
/// stops, so nothing more goes to or comes from Signal here.
Future<void> stopHere(GuildStore store) async {
  appNavigator.currentState?.pushAndRemoveUntil(
    MaterialPageRoute<void>(builder: (_) => MovedScreen(native: store.updates.native)),
    (_) => false,
  );
  unawaited(NativeBackground.setStay(false));
  unawaited(LaterAlarms.stop());
  try {
    await store.guild.stop();
  } catch (e) {
    debugPrint('move: stopping the account: $e');
  }
}

/// The move, from the old app: Show me on the update banner (updates.dart).
class MoveScreen extends StatefulWidget {
  const MoveScreen({super.key, required this.updates, this.backup, this.me = '', this.demo = false});
  final UpdateWatcher updates;

  /// Settings' Create backup.
  final Future<BackupMade?> Function(BuildContext context)? backup;

  /// The account the backup is of, and whether it's the demo's.
  final String me;
  final bool demo;

  @override
  State<MoveScreen> createState() => _MoveScreenState();
}

class _MoveScreenState extends State<MoveScreen> with WidgetsBindingObserver {
  /// Made here: its key is only ever in memory, handed to the new app.
  BackupMade? made;
  Json target = const {};
  bool opening = false;
  bool opened = false;
  String? openError;

  UpdateWatcher get u => widget.updates;
  String get name => u.offer?.name ?? 'the new version';

  /// The new app is installed here, signed with sigcord's key.
  bool get installed => target['pinned'] == true || u.newApp == 'installed';

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _refresh();
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    super.dispose();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.resumed) _refresh();
  }

  Future<void> _refresh() async {
    final t = await u.native.moveState();
    if (mounted) setState(() => target = t);
  }

  Future<void> _backup() async {
    final b = widget.backup;
    if (b == null) return;
    final m = await b(context);
    if (m != null && mounted) setState(() => made = m);
  }

  Future<void> _open() async {
    final m = made;
    if (m == null) return;
    setState(() {
      opening = true;
      openError = null;
    });
    final why = await u.native.moveOpen(backup: m.path, key: m.key, me: widget.me, demo: widget.demo);
    if (!mounted) return;
    setState(() {
      opening = false;
      opened = why.isEmpty;
      openError = why.isEmpty ? null : why;
    });
  }

  Future<void> _stop() async {
    final go = await showDialog<bool>(
      context: context,
      builder: (ctx) => AlertDialog(
        scrollable: true,
        title: const Text('Stop this copy?'),
        content: const Text(
          'It stops for good: it won’t send or receive anything more, and only says where sigcord went. Do this once '
          'the new app has your account and servers.',
        ),
        actions: [
          TextButton(onPressed: () => Navigator.pop(ctx, false), child: const Text('Cancel')),
          FilledButton(onPressed: () => Navigator.pop(ctx, true), child: const Text('Stop this copy')),
        ],
      ),
    );
    if (go != true) return;
    await u.native.moveStop();
    u.stopped();
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
        listenable: u,
        builder: (context, _) {
          final muted = TextStyle(color: Palette.muted, height: 1.35);
          final step2 = switch (u.newApp) {
            'permission' => 'Allow “Install unknown apps” for sigcord, then come back here.',
            'confirming' => 'Confirm on Android’s screen.',
            _ => null,
          };
          return Scaffold(
            appBar: AppBar(title: const Text('sigcord has moved')),
            body: ListView(padding: const EdgeInsets.all(20), children: [
              Text(
                'sigcord $name is a new app, signed with sigcord’s own key instead of the old testing one, and it’s '
                'where updates come from now. It installs beside this copy, nothing uninstalled first, and your servers, '
                'settings and history come over in a backup. Then this copy stops.',
                style: TextStyle(color: Palette.text, height: 1.35),
              ),
              MoveStep(
                n: 1,
                title: 'Back up',
                body: 'Your servers, settings and message history, encrypted with a recovery key. The new app gets the '
                    'backup and its key straight from this one.',
                done: made == null ? null : 'Backed up',
                action: widget.backup == null
                    ? null
                    : FilledButton.icon(
                        onPressed: _backup,
                        icon: const Icon(Icons.backup_outlined, size: 18),
                        label: Text(made == null ? 'Create backup' : 'Back up again'),
                      ),
              ),
              MoveStep(
                n: 2,
                title: 'Install the new app',
                body: 'Android asks you to confirm. Nothing here changes or goes.',
                done: installed ? 'Installed' : null,
                note: installed ? null : step2,
                error: installed ? null : u.moveError,
                action: installed
                    ? null
                    : FilledButton.icon(
                        onPressed: u.newApp == 'confirming' ? null : u.installNewApp,
                        icon: const Icon(Icons.install_mobile_rounded, size: 18),
                        label: const Text('Install'),
                      ),
              ),
              MoveStep(
                n: 3,
                title: 'Open it',
                body: made == null && installed ? 'Back up first: it opens with your backup.' : 'It opens with your backup.',
                done: opened ? 'Opened: carry on there.' : null,
                error: openError,
                action: FilledButton.icon(
                  onPressed: made != null && installed && !opening ? _open : null,
                  icon: opening
                      ? const SizedBox(width: 18, height: 18, child: CircularProgressIndicator(strokeWidth: 2))
                      : const Icon(Icons.open_in_new_rounded, size: 18),
                  label: const Text('Open the new sigcord'),
                ),
              ),
              const MoveStep(
                n: 4,
                title: 'Link and restore there',
                body: 'Link the new app to your Signal account as you did this one (Signal on your phone: Settings › '
                    'Linked devices), then restore. Once it has restored, this copy stops by itself, and you can '
                    'uninstall it.',
              ),
              const SizedBox(height: 18),
              Text('Set the new app up another way?', style: muted),
              Align(
                alignment: Alignment.centerLeft,
                child: TextButton(onPressed: _stop, child: const Text('Stop this copy now')),
              ),
              Text('Not now? This copy keeps working, but gets no more updates.', style: muted),
            ]),
          );
        },
      );
}

/// What the old app shows, and all it does, once it has moved.
class MovedScreen extends StatefulWidget {
  const MovedScreen({super.key, this.native});
  final UpdateNative? native;

  @override
  State<MovedScreen> createState() => _MovedScreenState();
}

class _MovedScreenState extends State<MovedScreen> with WidgetsBindingObserver {
  late final UpdateNative native = widget.native ?? UpdateNative();
  bool installed = false;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _refresh();
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    super.dispose();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.resumed) _refresh();
  }

  Future<void> _refresh() async {
    final t = await native.moveState();
    if (mounted) setState(() => installed = t['pinned'] == true);
  }

  @override
  Widget build(BuildContext context) => Scaffold(
        backgroundColor: Palette.rail,
        body: SafeArea(
          child: Center(
            child: SingleChildScrollView(
              padding: const EdgeInsets.all(28),
              child: ConstrainedBox(
                constraints: const BoxConstraints(maxWidth: 420),
                child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
                  Icon(Icons.drive_file_move_rounded, size: 56, color: Palette.blurple),
                  const SizedBox(height: 18),
                  Text('sigcord moved',
                      textAlign: TextAlign.center, style: TextStyle(fontSize: 26, fontWeight: FontWeight.w800, color: Palette.header)),
                  const SizedBox(height: 10),
                  Text('Open the new app, then uninstall this one.',
                      textAlign: TextAlign.center, style: TextStyle(fontSize: 16, color: Palette.text, height: 1.35)),
                  const SizedBox(height: 10),
                  Text(
                    'This copy has stopped: it doesn’t send or receive anything, so your account runs in the new sigcord '
                    'only.',
                    textAlign: TextAlign.center,
                    style: TextStyle(color: Palette.muted, height: 1.35),
                  ),
                  const SizedBox(height: 28),
                  if (installed) ...[
                    FilledButton.icon(
                      onPressed: () => native.openNew(),
                      style: FilledButton.styleFrom(padding: const EdgeInsets.symmetric(vertical: 14)),
                      icon: const Icon(Icons.open_in_new_rounded, size: 18),
                      label: const Text('Open the new sigcord'),
                    ),
                    const SizedBox(height: 10),
                  ],
                  OutlinedButton.icon(
                    onPressed: () => native.appInfo(),
                    style: OutlinedButton.styleFrom(
                        foregroundColor: Palette.header,
                        side: BorderSide(color: Palette.divider),
                        padding: const EdgeInsets.symmetric(vertical: 14)),
                    icon: const Icon(Icons.info_outline_rounded, size: 18),
                    label: const Text('Open App info'),
                  ),
                  const SizedBox(height: 6),
                  Text('Uninstall it there.', textAlign: TextAlign.center, style: TextStyle(fontSize: 12.5, color: Palette.muted)),
                  const SizedBox(height: 20),
                  Text(
                    'Signal on your phone still lists this copy under Settings › Linked devices: remove the older of the '
                    'two sigcords there.',
                    textAlign: TextAlign.center,
                    style: TextStyle(fontSize: 12.5, color: Palette.muted, height: 1.35),
                  ),
                ]),
              ),
            ),
          ),
        ),
      );
}

/// The new app, opened by the old one with its backup: link, then it's
/// restored (main.dart's start screen shows this instead of its buttons).
class MoveInCard extends StatelessWidget {
  const MoveInCard({super.key, required this.onLink, this.onDemo, required this.onSkip, this.busy = false});
  final VoidCallback onLink;

  /// Debug and profile builds, when the old app ran the demo: restore into
  /// a demo install instead (no account to link in a test).
  final VoidCallback? onDemo;
  final VoidCallback onSkip;
  final bool busy;

  @override
  Widget build(BuildContext context) => Column(crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: [
        Container(
          padding: const EdgeInsets.all(14),
          decoration: BoxDecoration(color: Palette.sidebar, borderRadius: BorderRadius.circular(10)),
          child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
            Text('Moving in', style: TextStyle(color: Palette.header, fontWeight: FontWeight.w700, fontSize: 16)),
            const SizedBox(height: 6),
            Text(
              'Your backup from the old sigcord is here. Link this app to your Signal account, as you did the old one, '
              'and it’s restored straight after. Then the old one stops by itself.',
              style: TextStyle(color: Palette.muted, height: 1.35),
            ),
          ]),
        ),
        const SizedBox(height: 16),
        FilledButton(
          onPressed: busy ? null : onLink,
          style: FilledButton.styleFrom(backgroundColor: Palette.blurple, padding: const EdgeInsets.symmetric(vertical: 16)),
          child: const Text('Link your Signal account'),
        ),
        if (onDemo != null) ...[
          const SizedBox(height: 12),
          OutlinedButton(
            onPressed: busy ? null : onDemo,
            style: OutlinedButton.styleFrom(
                foregroundColor: Palette.header, side: BorderSide(color: Palette.divider), padding: const EdgeInsets.symmetric(vertical: 16)),
            child: const Text('Restore into the demo'),
          ),
        ],
        const SizedBox(height: 4),
        TextButton(onPressed: busy ? null : onSkip, child: Text('Set up without it', style: TextStyle(color: Palette.muted))),
      ]);
}

/// A numbered step of the move.
class MoveStep extends StatelessWidget {
  const MoveStep({super.key, required this.n, required this.title, required this.body, this.action, this.done, this.note, this.error});
  final int n;
  final String title;
  final String body;
  final Widget? action;
  final String? done;

  /// Where it's got to, when that's up to the person (Android's screens).
  final String? note;
  final String? error;

  @override
  Widget build(BuildContext context) => Padding(
        padding: const EdgeInsets.only(top: 14),
        child: Material(
          color: Palette.sidebar,
          borderRadius: BorderRadius.circular(10),
          child: Padding(
            padding: const EdgeInsets.all(14),
            child: Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
              CircleAvatar(
                radius: 13,
                backgroundColor: Palette.blurple,
                child: Text('$n', style: TextStyle(color: Palette.onAccent, fontWeight: FontWeight.w700, fontSize: 13)),
              ),
              const SizedBox(width: 12),
              Expanded(
                child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                  Text(title, style: TextStyle(color: Palette.header, fontWeight: FontWeight.w700, fontSize: 15.5)),
                  const SizedBox(height: 4),
                  Text(body, style: TextStyle(color: Palette.muted, height: 1.35)),
                  if (done != null) ...[
                    const SizedBox(height: 8),
                    Row(children: [
                      Icon(Icons.check_circle_rounded, size: 18, color: Palette.blurple),
                      const SizedBox(width: 6),
                      Expanded(child: Text(done!, style: TextStyle(color: Palette.text))),
                    ]),
                  ],
                  if (note != null) ...[
                    const SizedBox(height: 8),
                    Text(note!, style: TextStyle(color: Palette.text)),
                  ],
                  if (error != null) ...[
                    const SizedBox(height: 8),
                    Text(error!, style: TextStyle(color: Palette.danger)),
                  ],
                  if (action != null) ...[
                    const SizedBox(height: 10),
                    action!,
                  ],
                ]),
              ),
            ]),
          ),
        ),
      );
}
