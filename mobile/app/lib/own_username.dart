// Our own Signal username (docs/design/own-profile.md, Our username): at the
// foot of My profile, with its link and QR code to copy, share or scan, and
// one tap to copy it in the status sheet. What it is and every word are
// core's (guild_core::own_username), asked again when core says the account's
// record may have changed.

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:qr_flutter/qr_flutter.dart';

import 'attachments.dart' show NativeFiles;
import 'copied.dart';
import 'store.dart' show Json;
import 'theme.dart';

/// Draws core's `own_username` view, and again as it changes; nothing until
/// it's read.
class OwnUsername extends StatefulWidget {
  const OwnUsername({super.key, required this.call, required this.changes, required this.builder});
  final Future<dynamic> Function(String method, [Map<String, dynamic> params]) call;

  /// Core's changes (`guild.changes`).
  final Stream<Map<String, dynamic>> changes;
  final Widget Function(BuildContext context, Json view) builder;

  @override
  State<OwnUsername> createState() => _OwnUsernameState();
}

class _OwnUsernameState extends State<OwnUsername> {
  Json? _view;
  late final StreamSubscription<Map<String, dynamic>> _sub;

  @override
  void initState() {
    super.initState();
    _sub = widget.changes.listen((c) {
      if (c['type'] == 'servers') _read();
    });
    _read();
  }

  @override
  void dispose() {
    _sub.cancel();
    super.dispose();
  }

  Future<void> _read() async {
    try {
      final v = await widget.call('own_username');
      if (mounted && v is Map) setState(() => _view = v.cast<String, dynamic>());
    } catch (_) {
      // The session is stopping: what's shown stays.
    }
  }

  @override
  Widget build(BuildContext context) => _view == null ? const SizedBox.shrink() : widget.builder(context, _view!);
}

/// My profile's part: the username, what it's for, its link and its code.
class OwnUsernameSection extends StatelessWidget {
  const OwnUsernameSection({super.key, required this.view, required this.say});
  final Json view;

  /// Says that something was copied, where the system doesn't.
  final void Function(String) say;

  @override
  Widget build(BuildContext context) {
    final name = view['name'] as String?;
    final link = view['link'] as String?;
    final linkNote = view['link_note'] as String?;
    final small = TextStyle(fontSize: 12, color: Palette.muted);
    return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      Text((view['title'] as String).toUpperCase(), style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted)),
      const SizedBox(height: 4),
      if (name == null)
        Text(view['none'] as String? ?? '', style: TextStyle(fontSize: 16, color: Palette.header))
      else
        Row(children: [
          Expanded(child: Text(name, style: TextStyle(fontSize: 18, fontWeight: FontWeight.w700, color: Palette.header))),
          TextButton.icon(
            key: const ValueKey('own-username-copy'),
            onPressed: () => copyText(name, view['copied'] as String, say, what: Copying.text),
            icon: const Icon(Icons.copy_rounded),
            label: Text(view['copy'] as String),
          ),
        ]),
      const SizedBox(height: 4),
      Text(view['note'] as String, style: small),
      if (link != null) ...[
        const SizedBox(height: 16),
        Center(
          child: Container(
            // White round it in every theme, or cameras can't read it.
            color: Colors.white,
            padding: const EdgeInsets.all(12),
            child: QrImageView(data: link, size: 200),
          ),
        ),
        const SizedBox(height: 12),
        Text(link, textAlign: TextAlign.center, style: TextStyle(color: Palette.muted, fontSize: 12.5)),
        Wrap(alignment: WrapAlignment.center, spacing: 4, children: [
          TextButton.icon(
            key: const ValueKey('own-username-copy-link'),
            onPressed: () => copyText(link, view['link_copied'] as String, say, what: Copying.link),
            icon: const Icon(Icons.copy_rounded),
            label: Text(view['copy_link'] as String),
          ),
          TextButton.icon(
            key: const ValueKey('own-username-share'),
            onPressed: () => NativeFiles.shareText(link),
            icon: const Icon(Icons.share_outlined),
            label: Text(view['share_link'] as String),
          ),
        ]),
      ],
      if (linkNote != null) Padding(padding: const EdgeInsets.only(top: 8), child: Text(linkNote, style: small)),
    ]);
  }
}

/// The status sheet's Copy Username; nothing without one.
class CopyUsernameTile extends StatelessWidget {
  const CopyUsernameTile({super.key, required this.view, required this.say});
  final Json view;
  final void Function(String) say;

  @override
  Widget build(BuildContext context) {
    final name = view['name'] as String?;
    if (name == null) return const SizedBox.shrink();
    return ListTile(
      key: const ValueKey('status-copy-username'),
      leading: const Icon(Icons.copy_rounded),
      title: Text(view['menu'] as String),
      subtitle: Text(name),
      onTap: () {
        copyText(name, view['copied'] as String, say, what: Copying.text);
        Navigator.pop(context);
      },
    );
  }
}
