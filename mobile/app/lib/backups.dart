// Encrypted backups of this app's data (servers, settings, message history;
// never Signal's keys). Made from Settings; restored right after linking
// this app again, before it starts on its fresh data folder.

import 'dart:async';
import 'dart:io';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show PlatformException;

import 'attachments.dart';
import 'copied.dart';
import 'main.dart' show appDataDir;
import 'native.dart';
import 'pure.dart';
import 'scheduled.dart' show Scheduling;
import 'store.dart';
import 'theme.dart';

/// A backup just made: its file and recovery key.
typedef BackupMade = ({String path, String key});

/// Settings → Create backup: write it to app storage, show the recovery
/// key once, offer the share sheet. Returns it (the move hands both to the
/// new app: move.dart), or null if it wasn't made. First, that scheduled
/// messages don't come along, if any wait ([leaving]: "backup" or "move").
Future<BackupMade?> showCreateBackup(BuildContext context, GuildStore store, {String leaving = 'backup'}) async {
  if (!await store.askLeavingScheduled(context, leaving) || !context.mounted) return null;
  final go = await showDialog<bool>(
    context: context,
    builder: (ctx) => AlertDialog(
      scrollable: true,
      title: const Text('Create backup'),
      content: const Text(
        'A backup holds your servers, settings and message history, encrypted with a new recovery key. Signal’s own '
        'keys aren’t in it: to restore, link this app to the same Signal account again and pick the backup.',
      ),
      actions: [
        TextButton(onPressed: () => Navigator.pop(ctx, false), child: const Text('Cancel')),
        FilledButton(onPressed: () => Navigator.pop(ctx, true), child: const Text('Create')),
      ],
    ),
  );
  if (go != true || !context.mounted) return null;
  final now = DateTime.now();
  String two(int n) => n.toString().padLeft(2, '0');
  final dir = Directory('${appDataDir()}/backups');
  // As the desktop names it (sigcord-YYYY-MM-DD), with the time: no save
  // dialog here to stop a second backup the same day overwriting the first.
  final path = '${dir.path}/sigcord-${now.year}-${two(now.month)}-${two(now.day)}-${two(now.hour)}${two(now.minute)}.sgbackup';
  String? key;
  // A spinner while it's written (a big history takes a moment).
  final spinner = showDialog<void>(
    context: context,
    barrierDismissible: false,
    builder: (_) => const AlertDialog(
      scrollable: true,
      content: Row(children: [
        SizedBox(width: 22, height: 22, child: CircularProgressIndicator(strokeWidth: 2.5)),
        SizedBox(width: 16),
        Expanded(child: Text('Encrypting your backup…')),
      ]),
    ),
  );
  await store.run(() async {
    await dir.create(recursive: true);
    key = await store.guild.call('export_backup', {'path': path}) as String;
  });
  if (context.mounted) Navigator.of(context, rootNavigator: true).pop();
  await spinner;
  final k = key;
  if (k == null || !context.mounted) return null;
  await showDialog<void>(
    context: context,
    barrierDismissible: false,
    builder: (ctx) => RecoveryKeyDialog(recoveryKey: k, path: path, store: store),
  );
  return (path: path, key: k);
}

/// The recovery key, shown this once, and the backup file to share.
class RecoveryKeyDialog extends StatelessWidget {
  const RecoveryKeyDialog({super.key, required this.recoveryKey, required this.path, required this.store});
  final String recoveryKey;
  final String path;
  final GuildStore store;

  @override
  Widget build(BuildContext context) => AlertDialog(
        title: const Text('Your recovery key'),
        content: SingleChildScrollView(
          child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
            Container(
              padding: const EdgeInsets.all(12),
              decoration: BoxDecoration(color: Palette.danger.withValues(alpha: 0.14), borderRadius: BorderRadius.circular(8)),
              child: Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
                Icon(Icons.warning_amber_rounded, color: Palette.danger, size: 20),
                const SizedBox(width: 8),
                Expanded(
                  child: Text(
                    'This key is the only way to open the backup. It isn’t kept anywhere and won’t be shown again: '
                    'save it in a password manager or write it down.',
                    style: TextStyle(color: Palette.text, fontSize: 13.5),
                  ),
                ),
              ]),
            ),
            const SizedBox(height: 14),
            Container(
              width: double.infinity,
              padding: const EdgeInsets.all(12),
              decoration: BoxDecoration(color: Palette.rail, borderRadius: BorderRadius.circular(8)),
              // Not selectable: Copy key copies it as a secret (copied.dart),
              // as the computer's does; the selection menu's Copy wouldn't.
              child: Text(recoveryKey,
                  style: TextStyle(fontFamily: 'monospace', fontSize: 15, letterSpacing: 0.5, color: Palette.header)),
            ),
            const SizedBox(height: 8),
            Align(
              alignment: Alignment.centerRight,
              child: TextButton.icon(
                onPressed: () => copyText(recoveryKey, 'Recovery key copied.', store.showNotice, what: Copying.recoveryKey),
                icon: const Icon(Icons.copy_rounded, size: 18),
                label: const Text('Copy key'),
              ),
            ),
            const SizedBox(height: 4),
            Text('Saved as ${path.split('/').last} in this app’s storage. Share it somewhere safe, off this device.',
                style: TextStyle(fontSize: 12.5, color: Palette.muted)),
          ]),
        ),
        actions: [
          TextButton.icon(
            onPressed: () => NativeFiles.share(path, 'application/octet-stream'),
            icon: const Icon(Icons.ios_share_rounded, size: 18),
            label: const Text('Share backup'),
          ),
          FilledButton(onPressed: () => Navigator.pop(context), child: const Text('I’ve saved the key')),
        ],
      );
}

/// Right after linking, while this app's data folder is still empty:
/// restore a backup (the file and its recovery key) or start fresh. Pops
/// true once the app has started either way.
class RestoreScreen extends StatefulWidget {
  const RestoreScreen({super.key, required this.guild, this.preview = false, this.file, this.recoveryKey, this.onRestored});
  final Guild guild;

  /// For screenshots in the demo: nothing is restored.
  final bool preview;

  /// Already picked, with its key: the old app's backup, handed over when
  /// sigcord moved (move.dart).
  final PickedFile? file;
  final String? recoveryKey;

  /// After a restore (not Start fresh), before the app starts on it.
  final Future<void> Function()? onRestored;
  @override
  State<RestoreScreen> createState() => _RestoreScreenState();
}

class _RestoreScreenState extends State<RestoreScreen> {
  late PickedFile? file = widget.file;
  late final key = TextEditingController(text: widget.recoveryKey ?? '');
  bool busy = false, picking = false;
  String? error;

  bool get moving => widget.file != null;

  @override
  void dispose() {
    _drop(file);
    key.dispose();
    super.dispose();
  }

  /// Our copy of a picked backup, which holds all this account has here,
  /// goes as soon as it's done with. The old app's is move.dart's.
  void _drop(PickedFile? f) {
    if (f != null && f != widget.file) unawaited(NativeFiles.drop(f));
  }

  Future<void> _pick() async {
    setState(() {
      picking = true;
      error = null;
    });
    try {
      final f = await NativeFiles.pickBackup();
      if (f == null) return;
      if (!mounted) return _drop(f);
      _drop(file);
      setState(() => file = f);
    } catch (e) {
      if (mounted) setState(() => error = e is PlatformException ? e.message ?? e.code : '$e');
    } finally {
      if (mounted) setState(() => picking = false);
    }
  }

  Future<void> _run(String method, [Map<String, dynamic> args = const {}]) async {
    if (widget.preview) return;
    setState(() {
      busy = true;
      error = null;
    });
    try {
      await widget.guild.call(method, args);
      if (method == 'restore_backup') await widget.onRestored?.call();
      if (mounted) Navigator.pop(context, true);
    } catch (e) {
      // Our copy may have been taken away: the row mustn't name it still.
      final gone = file != null && file != widget.file && !File(file!.path).existsSync();
      if (mounted) {
        setState(() {
          busy = false;
          error = '$e';
          if (gone) file = null;
        });
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final f = file;
    final ready = f != null && key.text.trim().isNotEmpty && !busy;
    return PopScope(
      canPop: false,
      child: Scaffold(
        appBar: AppBar(title: const Text('Restore a backup?'), automaticallyImplyLeading: false),
        body: ListView(padding: const EdgeInsets.all(20), children: [
          Text('Linked!', style: TextStyle(fontSize: 22, fontWeight: FontWeight.w800, color: Palette.header)),
          const SizedBox(height: 8),
          Text(
            moving
                ? 'Your backup from the old sigcord is here, with its key. Restore it now to bring your servers, settings '
                    'and message history over. Then the old sigcord stops by itself.'
                : 'If you made a backup in signal-guilds before, restore it now to get your servers, settings and message '
                    'history back. It has to be from this same Signal account. You can only do this now, before the app starts.',
            style: TextStyle(color: Palette.muted, height: 1.35),
          ),
          const SizedBox(height: 20),
          Material(
            color: Palette.sidebar,
            borderRadius: BorderRadius.circular(10),
            child: ListTile(
              leading: const Icon(Icons.insert_drive_file_outlined),
              title: Text(moving && f == widget.file ? 'Your backup from the old sigcord' : f?.name ?? 'Pick the backup file'),
              subtitle: Text(f == null ? 'A .sgbackup file' : Pure.sizeText(f.size)),
              // A large one takes a while to copy in.
              trailing: picking
                  ? const SizedBox(width: 18, height: 18, child: CircularProgressIndicator(strokeWidth: 2))
                  : const Icon(Icons.folder_open_rounded),
              onTap: busy ? null : _pick,
            ),
          ),
          const SizedBox(height: 14),
          TextField(
            controller: key,
            enabled: !busy,
            autocorrect: false,
            enableSuggestions: false,
            minLines: 1,
            maxLines: 3,
            style: const TextStyle(fontFamily: 'monospace'),
            decoration: const InputDecoration(labelText: 'Recovery key', hintText: 'The key shown when the backup was made'),
            onChanged: (_) => setState(() {}),
          ),
          if (error != null) ...[
            const SizedBox(height: 12),
            Text(error!, style: TextStyle(color: Palette.danger)),
          ],
          const SizedBox(height: 20),
          FilledButton.icon(
            onPressed: ready ? () => _run('restore_backup', {'path': f.path, 'key': key.text.trim()}) : null,
            icon: busy
                ? const SizedBox(width: 18, height: 18, child: CircularProgressIndicator(strokeWidth: 2))
                : const Icon(Icons.settings_backup_restore_rounded),
            label: const Text('Restore and continue'),
          ),
          const SizedBox(height: 8),
          TextButton(onPressed: busy ? null : () => _run('skip_restore'), child: const Text('Start fresh instead')),
        ]),
      ),
    );
  }
}
