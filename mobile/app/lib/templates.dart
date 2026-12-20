// Server templates: a server's layout (channels, categories, roles and
// settings; no people or messages) as JSON to share, and new servers made
// from one.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'attachments.dart';
import 'pure.dart';
import 'store.dart';
import 'theme.dart';

/// This server's template, to share or copy.
Future<void> showTemplate(BuildContext context, GuildStore store) async {
  String json;
  try {
    json = await store.guild.call('export_template', {'server': store.serverId}) as String;
  } catch (e) {
    store.showNotice('$e');
    return;
  }
  if (!context.mounted) return;
  await Navigator.of(context).push(MaterialPageRoute(
    builder: (ctx) => Scaffold(
      appBar: AppBar(title: const Text('Server template'), actions: [
        IconButton(
          tooltip: 'Copy',
          icon: const Icon(Icons.copy_rounded),
          onPressed: () {
            Clipboard.setData(ClipboardData(text: json));
            store.showNotice('Template copied.');
          },
        ),
        IconButton(tooltip: 'Share', icon: const Icon(Icons.share_rounded), onPressed: () => NativeFiles.shareText(json)),
      ]),
      body: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(16, 12, 16, 8),
          child: Text(
            'Channels, categories, roles and settings, without people or messages. Anyone can make a server laid out '
            'like this one from it.',
            style: TextStyle(color: Palette.muted),
          ),
        ),
        Expanded(
          child: Container(
            margin: const EdgeInsets.fromLTRB(12, 0, 12, 12),
            padding: const EdgeInsets.all(12),
            decoration: BoxDecoration(color: Palette.rail, borderRadius: BorderRadius.circular(8)),
            child: SingleChildScrollView(
              child: SelectableText(json, style: TextStyle(fontFamily: 'monospace', fontSize: 12, color: Palette.text)),
            ),
          ),
        ),
        SafeArea(
          top: false,
          child: Padding(
            padding: const EdgeInsets.fromLTRB(12, 0, 12, 12),
            child: FilledButton.icon(
              onPressed: () => NativeFiles.shareText(json),
              icon: const Icon(Icons.share_rounded),
              label: const Text('Share template'),
            ),
          ),
        ),
      ]),
    ),
  ));
}

Future<void> showCreateFromTemplate(BuildContext context, GuildStore store, {String? template}) =>
    Navigator.of(context).push(MaterialPageRoute(builder: (_) => CreateFromTemplateScreen(store: store, template: template)));

class CreateFromTemplateScreen extends StatefulWidget {
  const CreateFromTemplateScreen({super.key, required this.store, this.template});
  final GuildStore store;
  final String? template;
  @override
  State<CreateFromTemplateScreen> createState() => _CreateFromTemplateScreenState();
}

class _CreateFromTemplateScreenState extends State<CreateFromTemplateScreen> {
  late final template = TextEditingController(text: widget.template ?? '');
  final name = TextEditingController();
  bool busy = false;
  String? error;

  Future<void> _create() async {
    setState(() {
      busy = true;
      error = null;
    });
    try {
      final n = name.text.trim();
      final id = await widget.store.guild.call('create_server_from_template', {
        'template': template.text,
        if (n.isNotEmpty) 'name': n,
      }) as String;
      await widget.store.selectServer(id, openFirst: true);
      if (mounted) Navigator.pop(context);
    } catch (e) {
      if (mounted) setState(() => error = '$e');
    } finally {
      if (mounted) setState(() => busy = false);
    }
  }

  Widget _preview(Json p) {
    final problem = p['error'] as String?;
    return Padding(
      padding: const EdgeInsets.only(top: 6),
      child: Row(children: [
        Icon(problem == null ? Icons.check_circle_outline_rounded : Icons.error_outline_rounded,
            size: 16, color: problem == null ? Palette.green : Palette.danger),
        const SizedBox(width: 6),
        Expanded(
          child: Text(problem ?? '${p['name']} — ${p['summary']}',
              style: TextStyle(fontSize: 12.5, color: problem == null ? Palette.green : Palette.danger)),
        ),
      ]),
    );
  }

  @override
  Widget build(BuildContext context) => Scaffold(
        appBar: AppBar(title: const Text('Server from a template')),
        body: AbsorbPointer(
          absorbing: busy,
          child: ListView(padding: const EdgeInsets.all(16), children: [
            Text('Paste a template someone shared. The new server is yours, with none of their people or messages.',
                style: TextStyle(color: Palette.muted)),
            const SizedBox(height: 12),
            TextField(
              controller: template,
              minLines: 6,
              maxLines: 12,
              style: const TextStyle(fontFamily: 'monospace', fontSize: 12),
              decoration: InputDecoration(
                labelText: 'Template',
                alignLabelWithHint: true,
                errorText: error,
                errorMaxLines: 4,
                suffixIcon: IconButton(
                  tooltip: 'Paste',
                  icon: const Icon(Icons.content_paste_rounded),
                  onPressed: () async {
                    final t = (await Clipboard.getData(Clipboard.kTextPlain))?.text;
                    if (t != null) setState(() => template.text = t);
                  },
                ),
              ),
              onChanged: (_) => setState(() {}),
            ),
            // Core reads it first, as the desktop does: what it makes, or why it can't.
            if (template.text.trim().isNotEmpty) _preview(Pure.templatePreview(template.text)),
            const SizedBox(height: 12),
            TextField(
              controller: name,
              decoration: const InputDecoration(labelText: 'Server name', helperText: 'Empty keeps the template’s name'),
            ),
            const SizedBox(height: 20),
            if (busy)
              Column(children: [
                const CircularProgressIndicator(),
                const SizedBox(height: 12),
                Text('Making a Signal group for each channel…', style: TextStyle(color: Palette.muted)),
              ])
            else
              FilledButton(onPressed: template.text.trim().isEmpty ? null : _create, child: const Text('Create server')),
          ]),
        ),
      );
}
