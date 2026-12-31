// Encrypted backups of this app's data (servers, settings, message history;
// never Signal's keys). Made from Settings; restored right after linking
// this app again, before it starts on its fresh data folder.

import 'dart:async';
import 'dart:io';

import 'package:flutter/foundation.dart' show TargetPlatform, ValueListenable, defaultTargetPlatform;
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'admin.dart' show confirm;
import 'attachments.dart';
import 'copied.dart';
import 'main.dart' show appDataDir;
import 'move_restore.dart';
import 'native.dart';
import 'pure.dart';
import 'scheduled.dart' show Scheduling;
import 'store.dart';
import 'theme.dart';

/// Where backups made here stay until they're deleted. What hands them on
/// lets through this folder by its name (AttachmentProvider.kt, the iOS
/// FilesChannel's shared).
String backupsDir() => '${appDataDir()}/backups';

/// Settings → Create backup: write it to app storage, show the recovery
/// key once, offer the ways off the phone. First, that scheduled messages
/// don't come along, if any wait.
Future<void> showCreateBackup(BuildContext context, GuildStore store) async {
  if (!await store.askLeavingScheduled(context, 'backup') || !context.mounted) return;
  final go = await showDialog<bool>(
    context: context,
    builder: (ctx) => AlertDialog(
      scrollable: true,
      title: const Text('Create backup'),
      content: const Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
        Text(
          'A backup holds your servers, settings and message history, encrypted with a new recovery key. Signal’s own '
          'keys aren’t in it: to restore, link this app to the same Signal account again and pick the backup.',
        ),
        KeptBackups(),
      ]),
      actions: [
        TextButton(onPressed: () => Navigator.pop(ctx, false), child: const Text('Cancel')),
        FilledButton(onPressed: () => Navigator.pop(ctx, true), child: const Text('Create')),
      ],
    ),
  );
  if (go != true || !context.mounted) return;
  final now = DateTime.now();
  String two(int n) => n.toString().padLeft(2, '0');
  final dir = Directory(backupsDir());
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
  if (k == null || !context.mounted) return;
  await showDialog<void>(
    context: context,
    barrierDismissible: false,
    builder: (ctx) => RecoveryKeyDialog(recoveryKey: k, path: path, store: store),
  );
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
            Text('Your backup is ${path.split('/').last}, in this app’s storage, which goes if the app or the phone does. Put a copy somewhere else.',
                style: TextStyle(fontSize: 12.5, color: Palette.muted)),
            BackupWays(path: path),
          ]),
        ),
        actions: [
          FilledButton(onPressed: () => Navigator.pop(context), child: const Text('I’ve saved the key')),
        ],
      );
}

/// A backup's ways off this phone, and how the last one went. Only Android's
/// share sheet has no way to keep a file: iOS's has Save to Files.
class BackupWays extends StatefulWidget {
  const BackupWays({super.key, required this.path, this.more = const []});
  final String path;
  final List<Widget> more;

  @override
  State<BackupWays> createState() => _BackupWaysState();
}

class _BackupWaysState extends State<BackupWays> {
  bool _busy = false;
  String? _said;
  bool _failed = false;

  Future<void> _do(Future<bool?> Function() f, {String? done, required String failed}) async {
    setState(() {
      _busy = true;
      _said = null;
    });
    bool? ok;
    try {
      ok = await f();
    } catch (e) {
      debugPrint('backup: $e');
      ok = false;
    }
    if (!mounted) return;
    setState(() {
      _busy = false;
      _failed = ok == false;
      _said = switch (ok) { true => done, false => failed, null => null };
    });
  }

  @override
  Widget build(BuildContext context) => Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
        Wrap(children: [
          if (defaultTargetPlatform == TargetPlatform.android)
            TextButton.icon(
              onPressed: _busy ? null : () => _do(() => NativeFiles.saveCopy(widget.path), done: 'Saved a copy.', failed: 'Couldn’t save a copy there. Is there room for it?'),
              icon: const Icon(Icons.save_alt_rounded, size: 18),
              label: Text(_busy ? 'Saving…' : 'Save a copy'),
            ),
          TextButton.icon(
            onPressed: _busy
                ? null
                : () => _do(() async {
                      await NativeFiles.share(widget.path, 'application/octet-stream');
                      return null;
                    }, failed: 'Couldn’t share it.'),
            icon: const Icon(Icons.ios_share_rounded, size: 18),
            label: const Text('Share'),
          ),
          ...widget.more,
        ]),
        if (_said case final said?)
          Semantics(liveRegion: true, child: Text(said, style: TextStyle(fontSize: 12.5, color: _failed ? Palette.danger : Palette.green))),
      ]);
}

/// The backups still in this app's storage: each takes as much room as it
/// did, and would else be there for good, out of reach.
class KeptBackups extends StatefulWidget {
  const KeptBackups({super.key, this.dir});

  /// Where they are, if not in [backupsDir] (a test's).
  final String? dir;

  @override
  State<KeptBackups> createState() => _KeptBackupsState();
}

class _KeptBackupsState extends State<KeptBackups> {
  late List<File> _kept = _look();

  List<File> _look() {
    try {
      return [
        for (final f in Directory(widget.dir ?? backupsDir()).listSync())
          if (f is File && f.path.endsWith('.sgbackup')) f
      ]..sort((a, b) => b.path.compareTo(a.path));
    } on FileSystemException {
      return []; // none made yet
    }
  }

  Future<void> _delete(File f) async {
    if (!await confirm(context, 'Delete this backup?', '${f.path.split('/').last} goes from this phone. Copies you’ve put somewhere else stay.', 'Delete')) return;
    try {
      f.deleteSync();
    } on FileSystemException catch (e) {
      debugPrint('backup: $e');
    }
    if (mounted) setState(() => _kept = _look());
  }

  @override
  Widget build(BuildContext context) => _kept.isEmpty
      ? const SizedBox.shrink()
      : Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
          const SizedBox(height: 16),
          Text('Still in this app’s storage. Each opens only with its own recovery key.', style: TextStyle(fontSize: 12.5, color: Palette.muted)),
          for (final f in _kept) ...[
            const SizedBox(height: 10),
            Text('${f.path.split('/').last} · ${Pure.sizeText(f.statSync().size)}', style: TextStyle(fontSize: 13.5, color: Palette.text)),
            BackupWays(key: ValueKey(f.path), path: f.path, more: [
              TextButton.icon(
                onPressed: () => _delete(f),
                icon: const Icon(Icons.delete_outline_rounded, size: 18),
                label: const Text('Delete'),
                style: TextButton.styleFrom(foregroundColor: Palette.danger),
              ),
            ]),
          ],
        ]);
}

/// The old app's copy of everything and its key (move_in.dart). [early]: from
/// one of before the new app was linked first, so what came between isn't in
/// it.
typedef HandedOver = ({PickedFile file, String key, bool early});

/// Right after linking, while this app's data folder is still empty: bring
/// everything over from the old app, restore a backup (the file and its
/// recovery key) or start fresh. Pops true once the app has started either
/// way. Until then nothing is received, and an app that ends asks again at
/// its next start (guild_core::linking::restore).
class RestoreScreen extends StatefulWidget {
  const RestoreScreen({super.key, required this.guild, this.preview = false, this.arrives, this.old, this.onBring, this.onRestoring, this.onRestored});
  final Guild guild;

  /// For screenshots in the demo: nothing is restored.
  final bool preview;

  /// The old app's copy, handed over before this showed or while it does: it
  /// goes in by itself.
  final ValueListenable<HandedOver?>? arrives;

  /// The old app, while it's on this phone with an account: MoveNative.old's
  /// and ask's answers (null: it isn't).
  final ValueListenable<Json?>? old;

  /// Asks it to bring everything over, and opens it: null, or why not.
  final Future<String?> Function()? onBring;

  /// The old app's copy is about to be restored (true), or something else is
  /// (false); and it was.
  final Future<void> Function(bool on)? onRestoring;
  final Future<void> Function()? onRestored;
  @override
  State<RestoreScreen> createState() => _RestoreScreenState();
}

class _RestoreScreenState extends State<RestoreScreen> {
  late HandedOver? handed = widget.arrives?.value;
  late PickedFile? file = handed?.file;
  late final key = TextEditingController(text: handed?.key ?? '');
  bool busy = false, picking = false;
  String? error;

  /// The old app was opened for it; a file is to be picked instead.
  bool asked = false, picks = false;

  /// The old app's copy goes in by itself.
  bool get putting => handed != null && !handed!.early && file == handed!.file && !picks;

  Json? get old => widget.onBring == null ? null : widget.old?.value;
  bool get offers => old != null && old!['knows'] == true && old!['same'] != false;

  @override
  void initState() {
    super.initState();
    widget.arrives?.addListener(_arrived);
    widget.old?.addListener(_redraw);
    if (putting) WidgetsBinding.instance.addPostFrameCallback((_) => _putIn());
  }

  void _redraw() => setState(() {});

  void _arrived() {
    final a = widget.arrives?.value;
    if (a == null || busy) return;
    final was = file;
    setState(() {
      handed = a;
      file = a.file;
      key.text = a.key;
      error = null;
      picks = false;
    });
    _drop(was);
    if (putting) unawaited(_putIn());
  }

  Future<void> _putIn() async {
    if (!mounted || busy) return;
    await _restore();
  }

  Future<void> _restore() async {
    final f = file!;
    // The old app's: if this ends before it has heard, the next start tells
    // it. (If nothing was restored, the next start asks again, and forgets.)
    await widget.onRestoring?.call(f == handed?.file);
    await _run('restore_backup', {'path': f.path, 'key': key.text.trim()});
  }

  Future<void> _bring() async {
    setState(() => error = null);
    final why = await widget.onBring!();
    if (!mounted) return;
    setState(() {
      asked = why == null;
      error = why;
      // Another copy comes; this one couldn't go in.
      if (asked && putting) handed = file = null;
    });
  }

  /// With the old app here, starting without it can't be undone.
  Future<void> _fresh() async {
    if (offers || putting) {
      final go = await showDialog<bool>(
        context: context,
        builder: (ctx) => AlertDialog(
          scrollable: true,
          title: const Text('Start without it?'),
          content: const Text('Your servers’ settings and your message history stay in the old sigcord. To bring them over later, this one '
              'would have to be cleared and linked again.'),
          actions: [
            TextButton(onPressed: () => Navigator.pop(ctx, false), child: const Text('Cancel')),
            FilledButton(onPressed: () => Navigator.pop(ctx, true), child: const Text('Start fresh')),
          ],
        ),
      );
      if (go != true || !mounted) return;
    }
    await widget.onRestoring?.call(false);
    await _run('skip_restore');
  }

  @override
  void dispose() {
    widget.arrives?.removeListener(_arrived);
    widget.old?.removeListener(_redraw);
    _drop(file);
    key.dispose();
    super.dispose();
  }

  /// Our copy of a picked backup, which holds all this account has here,
  /// goes as soon as it's done with. The old app's is move.dart's.
  void _drop(PickedFile? f) {
    if (f != null && f != handed?.file && f != widget.arrives?.value?.file) unawaited(NativeFiles.drop(f));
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
      if (mounted) setState(() => error = '$e');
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
      if (method == 'restore_backup' && file == handed?.file) await widget.onRestored?.call();
      if (mounted) Navigator.pop(context, true);
    } catch (e) {
      // Our copy may have been taken away: the row mustn't name it still.
      final gone = file != null && file != handed?.file && !File(file!.path).existsSync();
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
  Widget build(BuildContext context) => PopScope(
        canPop: false,
        child: Scaffold(
          appBar: AppBar(title: Text(putting || (offers && !picks) ? 'Moving from the old sigcord' : 'Restore a backup?'), automaticallyImplyLeading: false),
          body: ListView(padding: const EdgeInsets.all(20), children: [
            if (putting)
              PuttingInPlace(error: error, onAgain: _putIn, onBring: offers ? _bring : null)
            else if (offers && !picks)
              BringOverOffer(old: old!, onBring: _bring, asked: asked, error: error)
            else
              ..._form(),
            if (!putting || error != null) ...[
              const SizedBox(height: 8),
              if (putting || (offers && !picks))
                TextButton(
                  onPressed: () => setState(() {
                    picks = true;
                    error = null;
                  }),
                  child: const Text('Restore a backup file instead'),
                )
              else if (offers || (picks && handed != null))
                TextButton(
                  onPressed: busy ? null : () => setState(() {
                        picks = false;
                        error = null;
                      }),
                  child: const Text('Bring it over from the old sigcord'),
                ),
              TextButton(onPressed: busy ? null : _fresh, child: const Text('Start fresh instead')),
            ],
          ]),
        ),
      );

  /// A backup's file and its key.
  List<Widget> _form() {
    final f = file;
    final ready = f != null && key.text.trim().isNotEmpty && !busy;
    final early = handed?.early == true;
    return [
      Text('Linked!', style: TextStyle(fontSize: 22, fontWeight: FontWeight.w800, color: Palette.header)),
      const SizedBox(height: 8),
      Text(
        early
            ? 'Your backup from the old sigcord is here, with its key. It was made before this one was linked: what came since isn’t '
                'in it. Hand it over from there once more to have that too, or restore it as it is.'
            : 'If you made a backup in sigcord before, restore it now to get your servers, settings and message '
                'history back. It has to be from this same Signal account. You can only do this now, before the app starts.',
        style: TextStyle(color: Palette.muted, height: 1.35),
      ),
      if (old?['same'] == false) ...[
        const SizedBox(height: 12),
        Text(wantWords('account'), style: TextStyle(color: Palette.text, height: 1.35)),
      ],
      const SizedBox(height: 20),
      Material(
        color: Palette.sidebar,
        borderRadius: BorderRadius.circular(10),
        child: ListTile(
          leading: const Icon(Icons.insert_drive_file_outlined),
          title: Text(f != null && f == handed?.file ? 'Your backup from the old sigcord' : f?.name ?? 'Pick the backup file'),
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
        onPressed: ready ? _restore : null,
        icon: busy
            ? const SizedBox(width: 18, height: 18, child: CircularProgressIndicator(strokeWidth: 2))
            : const Icon(Icons.settings_backup_restore_rounded),
        label: const Text('Restore and continue'),
      ),
    ];
  }
}
