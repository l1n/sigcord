// Incoming webhooks: a URL other services post to (Discord's format), whose
// posts show up in a channel under the webhook's name. A member's
// guild-admind takes the posts and sends them, so a webhook needs a host.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'copied.dart';
import 'emoji.dart';
import 'fit_title.dart';
import 'mod_reason.dart' show confirmAsk;
import 'pure.dart';
import 'store.dart';
import 'theme.dart';

/// A word of these screens, asked of core (guild_core::server_words::webhooks).
String _w(String key) => Pure.serverWords('webhooks')[key] as String;

Future<void> showWebhooks(BuildContext context, GuildStore store) async {
  final server = store.serverId;
  if (server == null) return;
  await Navigator.of(context).push(MaterialPageRoute<void>(builder: (_) => WebhooksScreen(store: store, server: server)));
}

class WebhooksScreen extends StatefulWidget {
  const WebhooksScreen({super.key, required this.store, required this.server});
  final GuildStore store;
  final String server;
  @override
  State<WebhooksScreen> createState() => _WebhooksScreenState();
}

class _WebhooksScreenState extends State<WebhooksScreen> {
  List<Json>? hooks;
  List<Json> hosts = [];

  GuildStore get store => widget.store;

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    try {
      final h = ((await store.guild.call('webhooks', {'server': widget.server})) as List).cast<Json>();
      final x = ((await store.guild.call('webhook_hosts', {'server': widget.server})) as List).cast<Json>();
      if (mounted) {
        setState(() {
          hooks = h;
          hosts = x;
        });
        // Screenshots: straight to the new-webhook sheet, once.
        if (screenshotFlags.remove('webhook-new') && x.isNotEmpty) _create();
      }
    } catch (e) {
      store.showNotice('$e');
      if (mounted) setState(() => hooks ??= []);
    }
  }

  Future<void> _delete(Json w) async {
    // Core's question, the desktop's too.
    if (!await confirmAsk(context, store, Pure.deleteWebhookConfirm(w['name'] as String? ?? ''))) return;
    await store.run(() => store.guild.call('delete_webhook', {'server': widget.server, 'id': w['id']}));
    await _load();
  }

  Future<void> _create() async {
    final made = await showModalBottomSheet<Json>(
      context: context,
      isScrollControlled: true,
      builder: (_) => _NewWebhook(store: store, server: widget.server, hosts: hosts),
    );
    if (made == null || !mounted) return;
    await _load();
    if (!mounted) return;
    final url = made['url'] as String?;
    await showDialog<void>(
      context: context,
      barrierDismissible: false,
      builder: (ctx) => AlertDialog(
        scrollable: true,
        title: Text(_w('ready')),
        content: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
          Text(Pure.sentences([_w('ready_note'), _w('once')]), style: TextStyle(color: Palette.muted)),
          const SizedBox(height: 12),
          Container(
            padding: const EdgeInsets.all(10),
            decoration: BoxDecoration(color: Palette.rail, borderRadius: BorderRadius.circular(8)),
            // Not selectable: Copy copies it as a secret (copied.dart), as
            // the computer's does; the selection menu's Copy wouldn't.
            child: Text(url ?? _w('no_url'),
                style: TextStyle(fontFamily: 'monospace', fontSize: 12.5, color: Palette.text)),
          ),
        ]),
        actions: [
          if (url != null)
            TextButton.icon(
              onPressed: () => copyText(url, _w('url_copied'), store.showNotice, what: Copying.webhookUrl),
              icon: const Icon(Icons.copy_rounded),
              label: Text(_w('copy')),
            ),
          FilledButton(onPressed: () => Navigator.pop(ctx), child: Text(Pure.button('done'))),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final h = hooks;
    return Scaffold(
      appBar: AppBar(title: FitTitle(Pure.page('webhooks'))),
      floatingActionButton: h == null
          ? null
          : FloatingActionButton.extended(onPressed: _create, icon: const Icon(Icons.add_link_rounded), label: Text(_w('new'))),
      body: h == null
          ? const Center(child: CircularProgressIndicator())
          : RefreshIndicator(
              onRefresh: _load,
              child: ListView(padding: const EdgeInsets.only(bottom: 96), children: [
                Padding(
                  padding: const EdgeInsets.fromLTRB(16, 12, 16, 8),
                  // It says so too when nobody here hosts them.
                  child: Text(Pure.serverLine('webhooks_intro', {'hosted': hosts.isNotEmpty}), style: TextStyle(color: Palette.muted)),
                ),
                if (h.isEmpty)
                  Padding(
                    padding: const EdgeInsets.all(32),
                    child: Center(child: Text(_w('none'), style: TextStyle(color: Palette.muted))),
                  ),
                for (final w in h)
                  ListTile(
                    leading: CircleAvatar(backgroundColor: Palette.rail, child: Icon(Icons.webhook_rounded, color: Palette.text)),
                    title: EmojiText(w['name'] as String? ?? '', store: store),
                    // Core's words, the computer's too.
                    subtitle: EmojiText('${w['line']}\n${w['made_by']}', store: store, ours: true),
                    isThreeLine: true,
                    trailing: IconButton(
                      tooltip: _w('delete'),
                      icon: Icon(Icons.delete_outline_rounded, color: Palette.danger),
                      onPressed: () => _delete(w),
                    ),
                  ),
              ]),
            ),
    );
  }
}

class _NoHosts extends StatelessWidget {
  const _NoHosts();
  @override
  Widget build(BuildContext context) => Container(
        margin: const EdgeInsets.fromLTRB(16, 4, 16, 8),
        padding: const EdgeInsets.all(12),
        decoration: BoxDecoration(color: Palette.rail, borderRadius: BorderRadius.circular(8)),
        child: Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
          Icon(Icons.dns_outlined, color: Palette.muted),
          const SizedBox(width: 10),
          Expanded(
            child: Text(_w('no_hosts'), style: TextStyle(color: Palette.text)),
          ),
        ]),
      );
}

/// Name, channel and host for a new webhook; pops with {id, token, url}.
class _NewWebhook extends StatefulWidget {
  const _NewWebhook({required this.store, required this.server, required this.hosts});
  final GuildStore store;
  final String server;
  final List<Json> hosts;
  @override
  State<_NewWebhook> createState() => _NewWebhookState();
}

class _NewWebhookState extends State<_NewWebhook> {
  final name = TextEditingController();
  String? channel;
  String? host;
  bool busy = false;

  // Core's rule, the computer's too: a server channel with a chat.
  // Each with core's name for it: "#general", "Lounge".
  late final List<Json> channels = Pure.webhookChannels(widget.store.allChannels.where((c) => c['id'] != null).toList());

  @override
  void initState() {
    super.initState();
    channel = (channels.where((c) => c['id'] == widget.store.channel?['id']).firstOrNull ?? channels.firstOrNull)?['id'] as String?;
    host = widget.hosts.firstOrNull?['aci'] as String?;
  }

  bool get _ready => name.text.trim().isNotEmpty && channel != null && host != null && !busy;

  /// Create Webhook, and the keyboard's Done.
  Future<void> _create() async {
    if (!_ready) return;
    setState(() => busy = true);
    Json? made;
    await widget.store.run(() async {
      made = await widget.store.guild.call('create_webhook', {
        'server': widget.server,
        'channel': channel,
        'name': name.text.trim(),
        'host': host,
      }) as Json;
    });
    if (!mounted) return;
    if (made != null) {
      Navigator.pop(context, made);
    } else {
      setState(() => busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final store = widget.store;
    final ok = _ready;
    return Padding(
      padding: EdgeInsets.only(bottom: MediaQuery.viewInsetsOf(context).bottom),
      child: SafeArea(
        child: SingleChildScrollView(
          padding: const EdgeInsets.fromLTRB(16, 16, 16, 12),
          child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: [
            Text(_w('new'), style: TextStyle(fontSize: 18, fontWeight: FontWeight.w800, color: Palette.header)),
            const SizedBox(height: 14),
            TextField(
              controller: name,
              autofocus: true,
              maxLength: Pure.limits['webhook_name'] as int,
              decoration: InputDecoration(labelText: _w('name'), hintText: _w('name_hint'), counterText: ''),
              onChanged: (_) => setState(() {}),
              onSubmitted: (_) => _create(),
            ),
            const SizedBox(height: 10),
            DropdownButtonFormField<String>(
              initialValue: channel,
              isExpanded: true,
              decoration: InputDecoration(labelText: _w('channel')),
              items: [
                for (final c in channels)
                  DropdownMenuItem(value: c['id'] as String, child: EmojiText(c['label'] as String, store: store, ours: true, maxLines: 1, overflow: TextOverflow.ellipsis)),
              ],
              onChanged: (v) => setState(() => channel = v),
            ),
            const SizedBox(height: 10),
            if (widget.hosts.isEmpty)
              const _NoHosts()
            else
              DropdownButtonFormField<String>(
                initialValue: host,
                isExpanded: true,
                decoration: InputDecoration(labelText: _w('host'), helperText: _w('host_note'), helperMaxLines: 12),
                items: [
                  for (final h in widget.hosts)
                    DropdownMenuItem(
                      value: h['aci'] as String,
                      child: EmojiText(Pure.facts([h['name'] as String?, h['base_url'] as String?]), store: store, ours: true, maxLines: 1, overflow: TextOverflow.ellipsis),
                    ),
                ],
                onChanged: (v) => setState(() => host = v),
              ),
            const SizedBox(height: 16),
            FilledButton(
              onPressed: ok ? _create : null,
              child: Text(_w('create')),
            ),
          ]),
        ),
      ),
    );
  }
}
