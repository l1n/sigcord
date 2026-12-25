// Importing Signal's own on-device backup: choose its folder, type its
// recovery key if the one from linking doesn't fit, and go. Every word, and
// what's wrong with a folder or a key, is core's
// (guild_core::backup_import); how it goes on is the history card's.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'attachments.dart' show NativeFiles;
import 'theme.dart';

typedef Call = Future<dynamic> Function(String method, [Map<String, dynamic> args]);

/// Settings' line for it.
class BackupImportTile extends StatefulWidget {
  const BackupImportTile({super.key, required this.call, required this.onTap});
  final Call call;
  final VoidCallback onTap;

  @override
  State<BackupImportTile> createState() => _BackupImportTileState();
}

class _BackupImportTileState extends State<BackupImportTile> {
  late final Future<dynamic> words = widget.call('backup_import_words');

  @override
  Widget build(BuildContext context) => FutureBuilder(
        future: words,
        builder: (_, s) {
          final w = s.data as Map?;
          if (w == null) return const SizedBox.shrink();
          return ListTile(
            leading: const Icon(Icons.drive_folder_upload_outlined),
            title: Text(w['title'] as String),
            subtitle: Text(w['about'] as String),
            onTap: widget.onTap,
          );
        },
      );
}

/// True once an import is under way: the history card shows the rest.
Future<bool?> showBackupImport(BuildContext context, Call call) =>
    Navigator.of(context).push(MaterialPageRoute<bool>(builder: (_) => BackupImportScreen(call: call)));

class BackupImportScreen extends StatefulWidget {
  const BackupImportScreen({super.key, required this.call, this.pick = NativeFiles.pickFolder});
  final Call call;

  /// The system's folder picker.
  final Future<String?> Function() pick;

  @override
  State<BackupImportScreen> createState() => _BackupImportScreenState();
}

class _BackupImportScreenState extends State<BackupImportScreen> {
  final key = TextEditingController();
  Map? words;
  String? folder;
  bool checking = false;

  /// Why it isn't being imported, from core.
  Map? refused;
  String? error;

  bool get needsKey => refused?['needs_key'] == true;

  @override
  void initState() {
    super.initState();
    widget.call('backup_import_words').then((w) {
      if (mounted) setState(() => words = w as Map);
    });
  }

  @override
  void dispose() {
    // Left while it was being looked at: it doesn't start by itself later.
    if (checking) widget.call('stop_import').ignore();
    key.dispose();
    super.dispose();
  }

  Future<void> _choose() async {
    try {
      final f = await widget.pick();
      if (f == null || !mounted) return;
      folder = f;
      key.clear();
      await _import();
    } catch (e) {
      if (mounted) setState(() => error = '$e');
    }
  }

  Future<void> _import() async {
    setState(() {
      checking = true;
      error = null;
    });
    Map? no;
    String? failed;
    try {
      no = await widget.call('import_backup', {'folder': folder, if (key.text.isNotEmpty) 'key': key.text}) as Map?;
    } catch (e) {
      failed = '$e';
    }
    if (!mounted) return;
    setState(() {
      checking = false;
      refused = no;
      error = failed;
    });
    // Under way: the card over the chat tells the rest.
    if (no == null && failed == null) Navigator.of(context).pop(true);
  }

  @override
  Widget build(BuildContext context) {
    final w = words;
    if (w == null) return const Scaffold();
    final no = refused;
    return Scaffold(
      appBar: AppBar(title: Text(w['title'] as String)),
      body: SafeArea(
        child: ListView(padding: const EdgeInsets.all(20), children: [
          Text(w['how'] as String, style: TextStyle(color: Palette.text, height: 1.4)),
          const SizedBox(height: 20),
          if (checking)
            Semantics(
              liveRegion: true,
              child: Row(children: [
                const SizedBox(width: 22, height: 22, child: CircularProgressIndicator(strokeWidth: 2.5)),
                const SizedBox(width: 14),
                Expanded(child: Text(w['checking'] as String, style: TextStyle(color: Palette.header))),
                TextButton(onPressed: () => widget.call('stop_import').ignore(), child: Text(w['cancel'] as String)),
              ]),
            )
          else ...[
            if (no != null || error != null)
              Semantics(
                liveRegion: true,
                child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                  Text(no?['title'] as String? ?? error!, style: TextStyle(color: Palette.header, fontSize: 16, fontWeight: FontWeight.w700)),
                  if (no != null) ...[
                    const SizedBox(height: 4),
                    Text(no['detail'] as String, style: TextStyle(color: Palette.muted, height: 1.35)),
                  ],
                  const SizedBox(height: 16),
                ]),
              ),
            if (needsKey) ...[
              TextField(
                controller: key,
                // A secret: hidden, and never learned by the keyboard.
                obscureText: true,
                autocorrect: false,
                enableSuggestions: false,
                enableIMEPersonalizedLearning: false,
                keyboardType: TextInputType.visiblePassword,
                decoration: InputDecoration(labelText: w['key_label'] as String),
                onChanged: (_) => setState(() {}),
                onSubmitted: (_) => _import(),
              ),
              const SizedBox(height: 16),
              FilledButton(onPressed: key.text.isEmpty ? null : _import, child: Text(w['import'] as String)),
              const SizedBox(height: 4),
              TextButton(onPressed: _choose, child: Text(w['choose_again'] as String)),
            ] else
              FilledButton(onPressed: _choose, child: Text((no == null ? w['choose'] : w['choose_again']) as String)),
          ],
        ]),
      ),
    );
  }
}
