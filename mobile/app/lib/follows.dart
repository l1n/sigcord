// Following an announcement channel into another server (Discord's
// "Follow"): its new posts are passed on into a channel there, headed by
// where they came from. Whoever follows passes them on, from their app.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'emoji.dart';
import 'fit_title.dart';
import 'mod_reason.dart' show confirmAsk;
import 'pure.dart';
import 'store.dart';
import 'theme.dart';

/// A word of these screens, asked of core (guild_core::server_words::follows).
String _w(String key) => Pure.serverWords('follows')[key] as String;

/// Pick where the open announcement channel's posts go.
Future<void> showFollowPicker(BuildContext context, GuildStore store) async {
  final ch = store.channel;
  final targets = store.followTargets;
  if (ch == null || targets.isEmpty) return;
  final picked = await showModalBottomSheet<Json>(
    context: context,
    isScrollControlled: true,
    builder: (ctx) => SafeArea(
      child: ConstrainedBox(
        constraints: BoxConstraints(maxHeight: MediaQuery.sizeOf(ctx).height * 0.7),
        child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 16, 16, 4),
            child: EmojiText(Pure.serverLine('follow_title', {'channel': ch['name'] as String? ?? ''}),
                store: store, ours: true, style: TextStyle(fontSize: 18, fontWeight: FontWeight.w800, color: Palette.header)),
          ),
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 0, 16, 10),
            child: EmojiText(Pure.serverLine('follow_about', {'channel': ch['name'] as String? ?? ''}),
                store: store, ours: true, style: TextStyle(color: Palette.muted)),
          ),
          Flexible(
            child: ListView(shrinkWrap: true, children: [
              for (final t in targets)
                ListTile(
                  leading: const Icon(Icons.tag),
                  title: EmojiText(t['label'] as String? ?? '', store: store, ours: true),
                  trailing: const Icon(Icons.chevron_right),
                  onTap: () => Navigator.pop(ctx, t),
                ),
            ]),
          ),
        ]),
      ),
    ),
  );
  if (picked != null) await store.followInto(picked);
}

/// Server settings → Channels Followed: announcement channels whose posts
/// come into this server's channels.
Future<void> showChannelFollows(BuildContext context, GuildStore store) async {
  final server = store.serverId;
  if (server == null) return;
  await Navigator.of(context).push(MaterialPageRoute<void>(builder: (_) => ChannelFollowsScreen(store: store, server: server)));
}

class ChannelFollowsScreen extends StatefulWidget {
  const ChannelFollowsScreen({super.key, required this.store, required this.server});
  final GuildStore store;
  final String server;
  @override
  State<ChannelFollowsScreen> createState() => _ChannelFollowsScreenState();
}

class _ChannelFollowsScreenState extends State<ChannelFollowsScreen> {
  List<Json>? follows;

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    try {
      final f = ((await widget.store.guild.call('channel_follows', {'server': widget.server})) as List).cast<Json>();
      if (mounted) setState(() => follows = f);
    } catch (e) {
      widget.store.showNotice('$e');
      if (mounted) setState(() => follows = []);
    }
  }

  Future<void> _remove(Json f) async {
    // Core's question, the desktop's too.
    if (!await confirmAsk(context, widget.store, Pure.stopFollowingConfirm(f['source'] as String? ?? '', f['target'] as String? ?? ''))) return;
    await widget.store.run(() => widget.store.guild.call('remove_channel_follow', {'server': widget.server, 'id': f['id']}));
    await _load();
  }

  @override
  Widget build(BuildContext context) {
    final store = widget.store;
    final f = follows;
    final manage = store.can('manage_channels');
    return Scaffold(
      appBar: AppBar(title: FitTitle(Pure.page('follows'))),
      body: f == null
          ? const Center(child: CircularProgressIndicator())
          : RefreshIndicator(
              onRefresh: _load,
              child: ListView(children: [
                Padding(
                  padding: const EdgeInsets.fromLTRB(16, 12, 16, 8),
                  child: Text(_w('intro'), style: TextStyle(color: Palette.muted)),
                ),
                if (f.isEmpty)
                  Padding(
                    padding: const EdgeInsets.all(32),
                    child: Center(child: Text(_w('none'), style: TextStyle(color: Palette.muted))),
                  ),
                for (final x in f)
                  ListTile(
                    leading: CircleAvatar(backgroundColor: Palette.rail, child: Icon(Icons.campaign_rounded, color: Palette.text)),
                    title: EmojiText(x['source'] as String? ?? '', store: store),
                    subtitle: EmojiText(
                        Pure.serverLine('follow_into', {'target': x['target'] as String? ?? '', 'mine': x['mine'] == true, 'by': x['by'] as String? ?? ''}),
                        store: store, ours: true),
                    trailing: manage || x['mine'] == true
                        ? IconButton(
                            tooltip: _w('stop'),
                            icon: Icon(Icons.link_off_rounded, color: Palette.danger),
                            onPressed: () => _remove(x),
                          )
                        : null,
                  ),
              ]),
            ),
    );
  }
}

/// Above a post passed on from a followed announcement channel.
class CrosspostLine extends StatelessWidget {
  const CrosspostLine({super.key, required this.store, required this.source});
  final GuildStore store;
  final String source;
  @override
  Widget build(BuildContext context) => Padding(
        padding: const EdgeInsets.only(top: 1, bottom: 2),
        child: EmojiText('📢 $source',
            store: store,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            style: TextStyle(fontSize: 12, fontWeight: FontWeight.w600, color: Palette.muted)),
      );
}
