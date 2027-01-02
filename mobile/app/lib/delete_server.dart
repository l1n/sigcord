// Delete Server, the owner's alone, as in Discord: the last row of Server
// settings, in red. Its question and words come from guild-core
// (delete_server_confirm), with the server's name to type before the red
// button works (typed_matches); delete_server does the rest. See
// DESIGN.md, Deleting a server.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'emoji.dart' show EmojiText;
import 'pure.dart';
import 'store.dart';
import 'theme.dart';

/// Server settings' Delete Server row, for the owner (caps.delete).
class DeleteServerTile extends StatelessWidget {
  const DeleteServerTile({super.key, required this.onTap});
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) => ListTile(
        key: const ValueKey('delete-server'),
        contentPadding: EdgeInsets.zero,
        leading: Icon(Icons.delete_forever_rounded, color: Palette.danger),
        title: Text(Pure.serverWords('overview')['delete'] as String, style: TextStyle(color: Palette.danger)),
        onTap: onTap,
      );
}

/// Ask, the name typed, then delete the open server. The server leaves
/// the list at once; the store moves to Home.
Future<void> confirmDeleteServer(BuildContext context, GuildStore store) async {
  final ask = Pure.deleteServerConfirm(store.tree?['name'] as String? ?? '');
  if (await typeToConfirm(context, store, ask)) await store.deleteServer();
}

/// A question (a TypeToConfirm: title, body, label, expect, wrong,
/// action, danger) whose button works only once `expect` is typed: until
/// then, pressing it shows `wrong` under the box. True when it went ahead.
Future<bool> typeToConfirm(BuildContext context, GuildStore store, Json ask) async {
  if (!context.mounted) return false;
  final ok = await showDialog<bool>(context: context, builder: (ctx) => _TypeToConfirm(store: store, ask: ask));
  return ok == true;
}

class _TypeToConfirm extends StatefulWidget {
  const _TypeToConfirm({required this.store, required this.ask});
  final GuildStore store;
  final Json ask;

  @override
  State<_TypeToConfirm> createState() => _TypeToConfirmState();
}

class _TypeToConfirmState extends State<_TypeToConfirm> {
  final _typed = TextEditingController();
  bool _wrong = false;

  @override
  void dispose() {
    _typed.dispose();
    super.dispose();
  }

  void _press() {
    if (Pure.typedMatches(widget.ask['expect'] as String, _typed.text)) {
      Navigator.pop(context, true);
    } else {
      setState(() => _wrong = true);
    }
  }

  @override
  Widget build(BuildContext context) {
    final ask = widget.ask;
    return AlertDialog(
      title: EmojiText(ask['title'] as String, store: widget.store, ours: true),
      content: SingleChildScrollView(
        child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
          EmojiText(ask['body'] as String, store: widget.store, ours: true, style: TextStyle(color: Palette.muted)),
          const SizedBox(height: 16),
          TextField(
            key: const ValueKey('type-to-confirm'),
            controller: _typed,
            autofocus: true,
            decoration: InputDecoration(labelText: ask['label'] as String, errorText: _wrong ? ask['wrong'] as String : null, errorMaxLines: 2),
            onChanged: (_) {
              if (_wrong) setState(() => _wrong = false);
            },
            // No onSubmitted: a red button wants pressing, as the computer's.
          ),
        ]),
      ),
      actions: [
        TextButton(onPressed: () => Navigator.pop(context, false), child: Text(Pure.button('cancel'))),
        FilledButton(
          key: const ValueKey('confirm-action'),
          style: ask['danger'] == true ? FilledButton.styleFrom(backgroundColor: Palette.dangerFill, foregroundColor: Colors.white) : null,
          onPressed: _press,
          child: Text(ask['action'] as String),
        ),
      ],
    );
  }
}
