// Invite links: a server's link (its control group's Signal invite link),
// who may use it, the people asking to join, and joining by a pasted link.

import 'dart:async';
import 'dart:math' as math;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'attachments.dart';
import 'copied.dart';
import 'emoji.dart';
import 'fit_title.dart';
import 'mod_reason.dart' show confirmAsk;
import 'pure.dart';
import 'store.dart';
import 'theme.dart';

/// A word of these screens, asked of core (guild_core::server_words::invites).
String _w(String key) => Pure.serverWords('invites')[key] as String;

/// Core's status for a link or an invite (InviteStatus: "3 of 10 uses",
/// "Used up"), with when it ends.
String inviteStatusLine(Json? status) =>
    status == null ? '' : Pure.inviteLine(status['line'] as String? ?? '', status['expires_at'] as int?);

/// The settings' Invite link row: core's name for the link's mode, and
/// why it's stopped if it has.
String inviteModeLine(Json? tree) {
  final mode = tree?['invites'] as String? ?? 'off';
  final modes = (Pure.inviteChoices()['modes'] as List).cast<Map>();
  final label = (modes.where((m) => m['mode'] == mode).firstOrNull ?? modes.first)['label'] as String;
  final status = tree?['invite_status'] as Json?;
  return Pure.facts([label, if (status?['spent'] == true) inviteStatusLine(status)]);
}

/// The invite link section of the "Invite people" sheet.
class InviteLinkPanel extends StatefulWidget {
  const InviteLinkPanel({super.key, required this.store, this.onRequests});
  final GuildStore store;
  final VoidCallback? onRequests;
  @override
  State<InviteLinkPanel> createState() => _InviteLinkPanelState();
}

class _InviteLinkPanelState extends State<InviteLinkPanel> {
  GuildStore get store => widget.store;
  bool busy = false;

  Future<void> _do(Future<void> Function() f) async {
    setState(() => busy = true);
    await store.run(() async {
      await f();
      // The link changes once Signal's group change lands.
      for (var i = 0; i < 20; i++) {
        await store.reload();
        if (!mounted) return;
        await Future<void>.delayed(const Duration(milliseconds: 150));
      }
    });
    if (mounted) setState(() => busy = false);
  }

  @override
  void initState() {
    super.initState();
    store.addListener(_changed);
  }

  @override
  void dispose() {
    store.removeListener(_changed);
    super.dispose();
  }

  void _changed() {
    if (mounted) setState(() {});
  }

  /// New limits; the one not being changed stays as it is (an expiry that
  /// has passed is dropped, since a link can't be made to end in the past).
  /// [secs] 0 and [uses] 0 stand for never and no limit.
  Future<void> _limits({int? secs, int? uses}) {
    final tree = store.tree;
    final now = DateTime.now().millisecondsSinceEpoch;
    int? exp = tree?['invite_expires_at'] as int?;
    if (exp != null && exp <= now) exp = null;
    if (secs != null) exp = secs == 0 ? null : now + secs * 1000;
    int? max = tree?['invite_max_uses'] as int?;
    if (uses != null) max = uses == 0 ? null : uses;
    return _do(() => store.guild.call('set_invite_limits', {'server': store.serverId, 'expires_at': exp, 'max_uses': max}));
  }

  /// How wide the longest of [choices] is, in the pickers' own letters. (A
  /// width isn't a font size: Android makes large ones less larger.)
  double _longest(BuildContext context, Map choices) {
    final p = TextPainter(textDirection: Directionality.of(context), textScaler: MediaQuery.textScalerOf(context));
    var most = 0.0;
    for (final c in [...choices['expiries'] as List, ...choices['max_uses'] as List]) {
      p
        ..text = TextSpan(text: c['label'] as String, style: Theme.of(context).textTheme.titleMedium)
        ..layout();
      most = math.max(most, p.width);
    }
    p.dispose();
    return most;
  }

  Widget _limitPickers() {
    final tree = store.tree;
    final exp = tree?['invite_expires_at'] as int?;
    final max = (tree?['invite_max_uses'] as int?) ?? 0;
    // Core's choices; a max set elsewhere stays one of them.
    final choices = Pure.inviteChoices(tree?['invite_max_uses'] as int?);
    // The expiry is a time, not one of the choices: show it as the current
    // pick (-1) until another is made.
    final expValue = exp == null ? 0 : -1;
    final expired = exp != null && DateTime.now().millisecondsSinceEpoch >= exp;
    final expiry = DropdownButtonFormField<int>(
      initialValue: expValue,
      isExpanded: true,
      decoration: InputDecoration(labelText: _w('expire_after')),
      items: [
        if (exp != null)
          DropdownMenuItem(value: -1, child: Text(expired ? _w('expired') : Pure.whenLabel(exp), overflow: TextOverflow.ellipsis)),
        for (final e in (choices['expiries'] as List).cast<Map>())
          DropdownMenuItem(value: (e['secs'] as int?) ?? 0, child: Text(e['label'] as String)),
      ],
      onChanged: busy ? null : (v) => v == null || v == -1 ? null : _limits(secs: v),
    );
    final uses = DropdownButtonFormField<int>(
      initialValue: max,
      isExpanded: true,
      decoration: InputDecoration(labelText: _w('max_uses')),
      items: [
        for (final u in (choices['max_uses'] as List).cast<Map>())
          DropdownMenuItem(value: (u['max'] as int?) ?? 0, child: Text(u['label'] as String)),
      ],
      onChanged: busy ? null : (v) => v == null ? null : _limits(uses: v),
    );
    return Padding(
      padding: const EdgeInsets.fromLTRB(16, 4, 16, 0),
      // Beside each other where the longest of either fits in half the width.
      child: LayoutBuilder(
        builder: (context, box) => (box.maxWidth - 12) / 2 >= 56 + _longest(context, choices)
            ? Row(children: [Expanded(child: expiry), const SizedBox(width: 12), Expanded(child: uses)])
            : Column(children: [expiry, const SizedBox(height: 12), uses]),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final mode = store.tree?['invites'] as String? ?? 'off';
    final link = store.tree?['invite_link'] as String?;
    final requests = (store.tree?['join_requests'] as int?) ?? 0;
    // Core's rule: whoever may invite sets the link (invite_members).
    final canMode = store.cap('invites');
    final status = store.tree?['invite_status'] as Json?;
    final dead = status?['spent'] == true ? status!['line'] as String : null;
    final limits = mode == 'off' || status == null || dead != null ? null : inviteStatusLine(status);
    return Column(crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: [
      Padding(
        padding: const EdgeInsets.fromLTRB(16, 0, 16, 6),
        child: Text(_w('link_heading'), style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted)),
      ),
      if (link != null)
        Container(
          margin: const EdgeInsets.symmetric(horizontal: 16),
          padding: const EdgeInsets.fromLTRB(12, 4, 4, 4),
          decoration: BoxDecoration(color: Palette.rail, borderRadius: BorderRadius.circular(8)),
          child: Row(children: [
            Expanded(
              child: SelectableText(link, maxLines: 1, style: TextStyle(fontFamily: 'monospace', fontSize: 13, color: Palette.text)),
            ),
            IconButton(
              tooltip: _w('copy_link'),
              icon: const Icon(Icons.copy_rounded, size: 20),
              onPressed: () => copyText(link, _w('link_copied'), store.showNotice, what: Copying.link),
            ),
            IconButton(
              tooltip: _w('share_link'),
              icon: const Icon(Icons.share_rounded, size: 20),
              onPressed: () => NativeFiles.shareText(Pure.serverLine('share_text', {'server': store.tree?['name'], 'link': link})),
            ),
          ]),
        )
      else if (dead != null)
        Container(
          margin: const EdgeInsets.symmetric(horizontal: 16),
          padding: const EdgeInsets.fromLTRB(12, 10, 12, 10),
          decoration: BoxDecoration(color: Palette.rail, borderRadius: BorderRadius.circular(8)),
          child: Row(children: [
            Icon(Icons.link_off_rounded, size: 20, color: Palette.danger),
            const SizedBox(width: 10),
            Expanded(
              child: Text.rich(TextSpan(children: [
                TextSpan(text: dead, style: TextStyle(fontWeight: FontWeight.w700, color: Palette.danger)),
                // Core's advice, the computer's too.
                TextSpan(text: '  ${Pure.inviteSpentAdvice(canMode)}', style: TextStyle(color: Palette.muted)),
              ])),
            ),
          ]),
        )
      else
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: 16),
          child: Text(
            Pure.inviteWords[mode == 'off' ? 'link_off' : 'link_coming'] as String,
            style: TextStyle(color: Palette.muted),
          ),
        ),
      if (limits != null)
        Padding(
          padding: const EdgeInsets.fromLTRB(18, 6, 16, 0),
          child: Row(children: [
            Icon(Icons.timer_outlined, size: 15, color: Palette.muted),
            const SizedBox(width: 6),
            Expanded(child: Text(limits, style: TextStyle(fontSize: 12.5, color: Palette.muted))),
          ]),
        ),
      if (canMode && mode != 'off') ...[
        const SizedBox(height: 6),
        _limitPickers(),
      ],
      if (canMode) ...[
        const SizedBox(height: 10),
        RadioGroup<String>(
          groupValue: mode,
          onChanged: (v) => _do(() => store.guild.call('set_invites', {'server': store.serverId, 'mode': v})),
          child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: [
            for (final m in (Pure.inviteChoices()['modes'] as List).cast<Map>())
              RadioListTile<String>(
                dense: true,
                enabled: !busy,
                value: m['mode'] as String,
                title: Text(m['label'] as String),
                subtitle: Text(m['meaning'] as String),
              ),
          ]),
        ),
      ],
      // One under the other where their words don't fit in a row.
      OverflowBar(alignment: link == null ? MainAxisAlignment.end : MainAxisAlignment.spaceBetween, overflowAlignment: OverflowBarAlignment.start, children: [
        if (link != null)
          TextButton.icon(
            onPressed: busy
                ? null
                : () async {
                    // Core's question, the desktop's too.
                    if (await confirmAsk(context, store, Pure.resetInviteLinkConfirm())) {
                      await _do(() => store.guild.call('reset_invite_link', {'server': store.serverId}));
                    }
                  },
            icon: const Icon(Icons.refresh_rounded),
            label: Text(_w('reset_link')),
          ),
        if (store.cap('join_requests'))
          TextButton.icon(
            onPressed: widget.onRequests ?? () => showJoinRequests(context, store),
            icon: Badge(isLabelVisible: requests > 0, label: Text('$requests'), child: const Icon(Icons.how_to_reg_rounded)),
            label: Text(Pure.page('join_requests')),
          ),
      ]),
      if (store.can('invite')) InviteCodesPanel(store: store),
      VanityNamePanel(store: store),
    ]);
  }
}

/// Discord's invites: codes riding on the server's link, each with its own
/// expiry and uses. Someone coming with one in our app is let in by its
/// maker's app while it's good (if the link asks first). Signal's own apps
/// see the server's ordinary link.
class InviteCodesPanel extends StatelessWidget {
  const InviteCodesPanel({super.key, required this.store});
  final GuildStore store;

  Future<void> _create(BuildContext context) async {
    // Core's choices; Discord's defaults: 7 days, no limit.
    final choices = Pure.inviteChoices();
    var secs = 7 * 24 * 3600;
    var uses = 0;
    final ok = await showDialog<bool>(
      context: context,
      builder: (ctx) => StatefulBuilder(
        builder: (ctx, set) => AlertDialog(
          scrollable: true,
          title: Text(_w('new_title')),
          content: Column(mainAxisSize: MainAxisSize.min, children: [
            DropdownButtonFormField<int>(
              initialValue: secs,
              isExpanded: true,
              decoration: InputDecoration(labelText: _w('expire_after')),
              items: [
                for (final e in (choices['expiries'] as List).cast<Map>())
                  DropdownMenuItem(value: (e['secs'] as int?) ?? 0, child: Text(e['label'] as String))
              ],
              onChanged: (v) => set(() => secs = v ?? secs),
            ),
            const SizedBox(height: 8),
            DropdownButtonFormField<int>(
              initialValue: uses,
              isExpanded: true,
              decoration: InputDecoration(labelText: _w('max_uses')),
              items: [
                for (final u in (choices['max_uses'] as List).cast<Map>())
                  DropdownMenuItem(value: (u['max'] as int?) ?? 0, child: Text(u['label'] as String))
              ],
              onChanged: (v) => set(() => uses = v ?? uses),
            ),
          ]),
          actions: [
            TextButton(onPressed: () => Navigator.pop(ctx, false), child: Text(Pure.button('cancel'))),
            FilledButton(onPressed: () => Navigator.pop(ctx, true), child: Text(_w('create_and_copy'))),
          ],
        ),
      ),
    );
    if (ok != true) return;
    final now = DateTime.now().millisecondsSinceEpoch;
    await store.run(() async {
      final url = await store.guild.call('create_invite_code', {
        'server': store.serverId,
        'expires_at': secs == 0 ? null : now + secs * 1000,
        'max_uses': uses == 0 ? null : uses,
      }) as String;
      await copyOnly(url, Copying.link);
      await store.reload();
      // Said where the system doesn't say it (copied.dart).
      if (appConfirmsCopy()) store.showNotice(_w('link_copied'));
    });
  }

  @override
  Widget build(BuildContext context) {
    final codes = ((store.tree?['invite_codes'] as List?) ?? []).cast<Json>();
    final on = (store.tree?['invites'] ?? 'off') != 'off';
    if (!on && codes.isEmpty) return const SizedBox();
    final manage = store.can('manage_server');
    return Column(crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: [
      Padding(
        padding: const EdgeInsets.fromLTRB(16, 12, 8, 0),
        child: Row(children: [
          Expanded(child: Text(_w('codes_heading'), style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted))),
          TextButton.icon(onPressed: on ? () => _create(context) : null, icon: const Icon(Icons.add_link_rounded), label: Text(_w('create'))),
        ]),
      ),
      Padding(
        padding: const EdgeInsets.fromLTRB(16, 0, 16, 4),
        child: Text(
          _w('codes_note'),
          style: TextStyle(fontSize: 12, color: Palette.muted),
        ),
      ),
      for (final c in codes)
        ListTile(
          dense: true,
          leading: Icon(c['live'] == true ? Icons.link_rounded : Icons.link_off_rounded, color: c['live'] == true ? Palette.muted : Palette.danger),
          title: Text.rich(TextSpan(children: [
            TextSpan(text: c['code'] as String, style: const TextStyle(fontFamily: 'monospace', fontWeight: FontWeight.w700)),
            const TextSpan(text: '  '),
            TextSpan(text: Pure.serverLine('made_by', {'name': '${c['by_name']}'}), style: TextStyle(color: Palette.muted, fontSize: 12)),
          ])),
          subtitle: Text(inviteStatusLine(c['status'] as Json?)),
          trailing: Row(mainAxisSize: MainAxisSize.min, children: [
            if (c['url'] is String && c['live'] == true)
              IconButton(
                tooltip: _w('copy_link'),
                icon: const Icon(Icons.copy_rounded, size: 20),
                onPressed: () => copyText(c['url'] as String, _w('link_copied'), store.showNotice, what: Copying.link),
              ),
            if (c['mine'] == true || manage)
              IconButton(
                tooltip: _w('delete'),
                icon: const Icon(Icons.delete_outline_rounded, size: 20),
                onPressed: () async {
                  if (!await confirmAsk(context, store, Pure.deleteInviteConfirm(c['code'] as String? ?? ''))) return;
                  await store.run(() async {
                    await store.guild.call('delete_invite_code', {'server': store.serverId, 'code': c['code']});
                    await store.reload();
                  });
                },
              ),
          ]),
        ),
    ]);
  }
}

/// The server's name to join by (Discord's vanity URL): the Signal
/// username of a member account that answers "join" with the invite link.
class VanityNamePanel extends StatefulWidget {
  const VanityNamePanel({super.key, required this.store});
  final GuildStore store;
  @override
  State<VanityNamePanel> createState() => _VanityNamePanelState();
}

class _VanityNamePanelState extends State<VanityNamePanel> {
  GuildStore get store => widget.store;
  final name = TextEditingController();
  String? current;
  String? host;
  String? error;
  bool loaded = false;
  bool busy = false;

  @override
  void initState() {
    super.initState();
    _load();
  }

  @override
  void dispose() {
    name.dispose();
    super.dispose();
  }

  Future<void> _load() async {
    try {
      final st = await store.serverSettings();
      if (!mounted) return;
      setState(() {
        current = st['vanity'] as String?;
        host = (st['vanity_host'] as Json?)?['name'] as String?;
        name.text = current ?? '';
        loaded = true;
      });
      // Screenshots: bring the field into view.
      if (screenshotFlags.remove('vanity')) {
        WidgetsBinding.instance.addPostFrameCallback((_) {
          if (mounted) Scrollable.ensureVisible(context, alignment: 0.2, duration: const Duration(milliseconds: 200));
        });
      }
    } catch (_) {
      if (mounted) setState(() => loaded = true);
    }
  }

  Future<void> _save(String? value) async {
    setState(() {
      busy = true;
      error = null;
    });
    try {
      await store.guild.call('set_vanity', {'server': store.serverId, 'name': value});
      await _load();
      store.showNotice(value == null ? _w('vanity_turned_off') : Pure.serverLine('vanity_saved', {'name': current ?? value}));
    } catch (e) {
      if (mounted) setState(() => error = '$e');
    } finally {
      if (mounted) setState(() => busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    if (!loaded) return const SizedBox.shrink();
    final can = store.can('manage_server');
    final v = current;
    if (!can && v == null) return const SizedBox.shrink();
    return Padding(
      padding: const EdgeInsets.fromLTRB(16, 8, 16, 8),
      child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: [
        Text(_w('vanity_heading'), style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted)),
        const SizedBox(height: 6),
        if (!can) ...[
          Row(children: [
            Expanded(child: SelectableText(v!, style: TextStyle(fontFamily: 'monospace', fontSize: 14, color: Palette.text))),
            IconButton(
              tooltip: _w('copy_name'),
              icon: const Icon(Icons.copy_rounded, size: 20),
              onPressed: () => copyText(v, _w('name_copied'), store.showNotice, what: Copying.text),
            ),
          ]),
          // What it's for, here rather than in the copy's notice, which
          // Android 13 and later leaves to its own (copied.dart).
          Text(_w('vanity_use'), style: TextStyle(fontSize: 12, color: Palette.muted)),
        ] else ...[
          TextField(
            controller: name,
            enabled: !busy,
            autocorrect: false,
            keyboardType: TextInputType.visiblePassword,
            decoration: InputDecoration(
              hintText: 'nightowls.01',
              prefixText: '@',
              errorText: error,
              errorMaxLines: 3,
              helperText: v != null && host != null ? Pure.serverLine('vanity_on', {'name': v, 'host': host}) : _w('vanity_note'),
              helperMaxLines: 12,
            ),
            onSubmitted: (t) => _save(t.trim().isEmpty ? null : t.trim()),
          ),
          const SizedBox(height: 6),
          OverflowBar(alignment: MainAxisAlignment.end, overflowAlignment: OverflowBarAlignment.end, spacing: 8, overflowSpacing: 4, children: [
            if (v != null) TextButton(onPressed: busy ? null : () => _save(null), child: Text(_w('remove_vanity'))),
            FilledButton(
              onPressed: busy ? null : () => _save(name.text.trim().isEmpty ? null : name.text.trim()),
              child: busy ? const SizedBox(width: 16, height: 16, child: CircularProgressIndicator(strokeWidth: 2)) : Text(Pure.button('save')),
            ),
          ]),
        ],
      ]),
    );
  }
}

Future<void> showJoinRequests(BuildContext context, GuildStore store) =>
    Navigator.of(context).push(MaterialPageRoute(builder: (_) => JoinRequestsScreen(store: store)));

class JoinRequestsScreen extends StatefulWidget {
  const JoinRequestsScreen({super.key, required this.store});
  final GuildStore store;
  @override
  State<JoinRequestsScreen> createState() => _JoinRequestsScreenState();
}

class _JoinRequestsScreenState extends State<JoinRequestsScreen> {
  GuildStore get store => widget.store;
  List<Json>? requests;
  final busy = <String>{};
  late final server = store.serverId;
  StreamSubscription<Json>? _sub;
  bool _loading = false;
  bool _again = false;

  @override
  void initState() {
    super.initState();
    _load();
    // Someone asks, or what they're called comes in, as the page is open.
    _sub = store.guild.changes.listen((c) {
      if (const {'channels', 'members', 'profile', 'servers'}.contains(c['type'])) _follow();
    });
  }

  @override
  void dispose() {
    _sub?.cancel();
    super.dispose();
  }

  /// Read again, once for the changes that come meanwhile.
  Future<void> _follow() async {
    _again = true;
    if (_loading) return;
    _loading = true;
    while (_again && mounted) {
      _again = false;
      await _load(quiet: true);
    }
    _loading = false;
  }

  /// [quiet]: nobody asked, so what's shown stays if it fails.
  Future<void> _load({bool quiet = false}) async {
    try {
      final r = ((await store.guild.call('join_requests', {'server': server})) as List).cast<Json>();
      if (mounted) setState(() => requests = r);
    } catch (e) {
      if (quiet) return;
      store.showNotice('$e');
      if (mounted) setState(() => requests = []);
    }
  }

  Future<void> _answer(Json r, String method, {bool sync = true}) async {
    setState(() => busy.add(r['aci'] as String));
    await store.run(() async {
      await store.guild.call(method, {'server': server, 'member': r['aci'], if (method == 'approve_join') 'sync': sync});
      store.showNotice(Pure.serverLine(method == 'deny_join' ? 'was_turned_down' : 'was_let_in', {'name': '${r['name']}'}));
      await store.reload();
    });
    // Signal's group change takes a moment to clear the request.
    for (var i = 0; i < 10 && mounted; i++) {
      await _load();
      if (!(requests ?? []).any((x) => x['aci'] == r['aci'])) break;
      await Future<void>.delayed(const Duration(milliseconds: 200));
    }
    if (mounted) setState(() => busy.remove(r['aci']));
  }

  @override
  Widget build(BuildContext context) {
    final list = requests;
    return Scaffold(
      appBar: AppBar(title: FitTitle(Pure.page('join_requests'))),
      body: list == null
          ? const Center(child: CircularProgressIndicator())
          : RefreshIndicator(
              onRefresh: _load,
              child: ListView(children: [
                Padding(
                  padding: const EdgeInsets.fromLTRB(16, 12, 16, 8),
                  child: Text(
                    Pure.serverLine('requests_note'),
                    style: TextStyle(color: Palette.muted),
                  ),
                ),
                if (list.isEmpty)
                  Padding(
                    padding: const EdgeInsets.all(32),
                    child: Text(Pure.serverLine('no_requests', {'mode': store.tree?['invites'] as String? ?? 'off'}), textAlign: TextAlign.center, style: TextStyle(color: Palette.muted)),
                  ),
                for (final r in list)
                  Padding(
                    padding: const EdgeInsets.fromLTRB(16, 8, 16, 8),
                    child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                      Row(children: [
                        CircleAvatar(
                          radius: 18,
                          backgroundColor: avatarColor(r['aci'] as String),
                          child: EmojiText(initialOf(r['name'] as String?), store: store),
                        ),
                        const SizedBox(width: 12),
                        Expanded(
                          child: EmojiText(r['name'] as String? ?? '',
                              store: store, style: TextStyle(fontWeight: FontWeight.w700, color: Palette.header)),
                        ),
                      ]),
                      const SizedBox(height: 8),
                      Wrap(spacing: 8, runSpacing: 6, children: [
                        FilledButton(
                          onPressed: busy.contains(r['aci']) ? null : () => _answer(r, 'approve_join'),
                          child: Text(_w('let_in')),
                        ),
                        OutlinedButton(
                          onPressed: busy.contains(r['aci']) ? null : () => _answer(r, 'approve_join', sync: false),
                          child: Text(_w('let_in_signal')),
                        ),
                        TextButton(
                          style: TextButton.styleFrom(foregroundColor: Palette.danger),
                          onPressed: busy.contains(r['aci']) ? null : () => _answer(r, 'deny_join'),
                          child: Text(_w('turn_down')),
                        ),
                      ]),
                      const Divider(height: 20),
                    ]),
                  ),
              ]),
            ),
    );
  }
}

Future<void> showJoinServer(BuildContext context, GuildStore store, {String? url}) =>
    Navigator.of(context).push(MaterialPageRoute(builder: (_) => JoinServerScreen(store: store, url: url)));

/// Paste an invite link, see what it's for, then join or ask to.
class JoinServerScreen extends StatefulWidget {
  const JoinServerScreen({super.key, required this.store, this.url});
  final GuildStore store;
  final String? url;
  @override
  State<JoinServerScreen> createState() => _JoinServerScreenState();
}

class _JoinServerScreenState extends State<JoinServerScreen> {
  GuildStore get store => widget.store;
  late final link = TextEditingController(text: widget.url ?? '');
  Json? preview;
  String? error;
  bool busy = false;

  /// What's being asked for while a vanity name resolves.
  String? resolving;

  /// The link behind the typed vanity name, once it's known.
  String? resolved;

  @override
  void initState() {
    super.initState();
    if (widget.url != null) _preview();
  }

  Future<void> _call(String method) async {
    final typed = link.text.trim();
    if (typed.isEmpty) return;
    setState(() {
      busy = true;
      error = null;
    });
    try {
      // A vanity name (nightowls.01): ask its account for the link first.
      // Core's rule: anything that isn't a link is a name.
      var url = typed;
      final input = Pure.joinInput(typed);
      if (input['kind'] == 'vanity') {
        if (resolved == null) {
          setState(() => resolving = input['value'] as String);
          resolved = await store.guild.callApart('resolve_vanity', {'name': input['value']}) as String;
        }
        url = resolved!;
      }
      final p = await store.guild.call(method, {'url': url}) as Json;
      if (!mounted) return;
      setState(() => preview = p);
      if (method == 'join_by_link' && p['joined'] == true) {
        store.showNotice(Pure.serverLine('joined_notice', {'server': '${p['title']}'}));
        await store.reload();
      }
    } catch (e) {
      if (mounted) setState(() => error = '$e');
    } finally {
      if (mounted) {
        setState(() {
          busy = false;
          resolving = null;
        });
      }
    }
  }

  Future<void> _preview() => _call('preview_invite');

  @override
  Widget build(BuildContext context) {
    final p = preview;
    return Scaffold(
      appBar: AppBar(title: FitTitle(_w('join_title'))),
      body: ListView(padding: const EdgeInsets.all(16), children: [
        Text(_w('join_intro'), style: TextStyle(color: Palette.muted)),
        const SizedBox(height: 12),
        TextField(
          controller: link,
          keyboardType: TextInputType.url,
          autocorrect: false,
          decoration: InputDecoration(
            labelText: _w('link_or_name'),
            hintText: Pure.serverLine('join_hint'),
            errorText: error,
            errorMaxLines: 3,
            suffixIcon: IconButton(
              tooltip: _w('paste'),
              icon: const Icon(Icons.content_paste_rounded),
              onPressed: () async {
                final t = (await Clipboard.getData(Clipboard.kTextPlain))?.text;
                if (t != null) {
                  link.text = t.trim();
                  _preview();
                }
              },
            ),
          ),
          onSubmitted: (_) => _preview(),
          onChanged: (_) => setState(() {
            preview = null;
            resolved = null;
          }),
        ),
        const SizedBox(height: 12),
        if (resolving != null)
          Padding(
            padding: const EdgeInsets.only(bottom: 12),
            child: Row(children: [
              const SizedBox(width: 18, height: 18, child: CircularProgressIndicator(strokeWidth: 2)),
              const SizedBox(width: 12),
              Expanded(
                child: Text(Pure.inviteResolving(resolving!), style: TextStyle(color: Palette.muted)),
              ),
            ]),
          ),
        if (p == null)
          FilledButton(onPressed: busy ? null : _preview, child: Text(_w('look_up')))
        else
          Card(
            color: Palette.sidebar,
            child: Padding(
              padding: const EdgeInsets.all(16),
              child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
                Row(children: [
                  CircleAvatar(
                    radius: 26,
                    backgroundColor: Palette.blurple,
                    child: Text(initialOf(p['title'] as String?),
                        style: TextStyle(fontWeight: FontWeight.w800, color: Palette.onAccent)),
                  ),
                  const SizedBox(width: 14),
                  Expanded(
                    child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                      EmojiText(p['title'] as String? ?? '',
                          store: store, style: TextStyle(fontSize: 18, fontWeight: FontWeight.w800, color: Palette.header)),
                      const SizedBox(height: 2),
                      // Core's line, the computer's too.
                      Text(
                        Pure.inviteFacts((p['member_count'] as int?) ?? 0, server: p['server'] == true, approval: p['approval'] == true),
                        style: TextStyle(color: Palette.muted),
                      ),
                    ]),
                  ),
                ]),
                if ((p['description'] as String? ?? '').isNotEmpty) ...[
                  const SizedBox(height: 10),
                  EmojiText(p['description'] as String, store: store, style: TextStyle(color: Palette.text)),
                ],
                const SizedBox(height: 16),
                if (p['joined'] == true)
                  _Status(icon: Icons.check_circle_rounded, color: Palette.green, text: Pure.inviteJoined(p['server'] == true))
                else if (p['requested'] == true)
                  _Status(
                    icon: Icons.hourglass_top_rounded,
                    color: Palette.warning,
                    text: Pure.inviteWords['asked'] as String,
                  )
                else
                  FilledButton(
                    onPressed: busy ? null : () => _call('join_by_link'),
                    // Core's word while it works, the computer's too.
                    child: Text(busy ? Pure.inviteWords['joining'] as String : Pure.serverLine('join_button', {'server': p['server'] == true, 'approval': p['approval'] == true})),
                  ),
              ]),
            ),
          ),
      ]),
    );
  }
}

class _Status extends StatelessWidget {
  const _Status({required this.icon, required this.color, required this.text});
  final IconData icon;
  final Color color;
  final String text;
  @override
  Widget build(BuildContext context) => Row(children: [
        Icon(icon, color: color),
        const SizedBox(width: 10),
        Expanded(child: Text(text, style: TextStyle(color: Palette.text, fontWeight: FontWeight.w600))),
      ]);
}
