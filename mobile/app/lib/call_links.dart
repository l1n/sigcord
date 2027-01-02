// Signal's call links, those we made most of all (docs/design/calls.md, Call
// links): the list, making one, looking one up, and changing or deleting one
// of ours. What a link is, what may be done with it and every word are
// core's (guild_core::calls::links, through `call_links`); the phone's
// RingRTC asks Signal's call server in between, and core takes in its answer.

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show PlatformException;

import 'call_ui.dart' show joinCallLink;
import 'calls.dart';
import 'copied.dart';
import 'emoji.dart' show EmojiText;
import 'mod_reason.dart' show confirmAsk;
import 'pure.dart';
import 'store.dart';
import 'theme.dart';

/// Core's side of the links and the call engine's, put together.
class CallLinks {
  const CallLinks(this.core, this.service);

  /// The bridge ([Guild.call]).
  final Future<dynamic> Function(String method, [Map<String, dynamic> params]) core;
  final CallService service;

  Future<dynamic> _ask(String ask, [Map<String, dynamic> of = const {}]) => core('call_links', {
        'ask': {'ask': ask, ...of},
      });

  /// Those we made, newest first (core's LinkView).
  Future<List<Json>> list() async => (await _ask('list') as List).cast<Json>();

  /// The call server's answer; one that never came (no credentials, say) is
  /// a failure in words already.
  Future<Json> _answer(Future<Json> Function() asked) async {
    try {
      return await asked();
    } catch (e) {
      final why = e is PlatformException ? e.message ?? e.code : '$e';
      return {
        'fail': {'other': why},
      };
    }
  }

  /// Any link, looked up; throws core's words.
  Future<Json> read(String link) async => await _ask('read', {'link': link, 'answer': await _answer(() => service.askLink(link))}) as Json;

  /// Look up those of ours core says are due.
  Future<void> readDue() async {
    for (final link in (await _ask('to_read') as List).cast<String>()) {
      try {
        await read(link);
      } catch (_) {
        // The list says so.
      }
    }
  }

  /// Make one: it as core lists it, and a word if its name wasn't saved.
  Future<({Json link, String? note})> make(String name) async {
    final a = await service.createLink(name);
    final info = a['info'] as Json?;
    if (info == null) {
      // Core's words for it.
      await _ask('read', {
        'link': a['link'],
        'answer': {'fail': a['fail']},
      });
      // Not translated: never seen: what it failed of was thrown above.
      throw const CallError("Couldn't make the call link");
    }
    final made = await _ask('made', {'info': info, 'asked': name}) as Json;
    return (link: made['link'] as Json, note: made['note'] as String?);
  }

  /// [change] one of ours (core's LinkChange); throws core's words, and then
  /// nothing was changed.
  Future<void> change(String room, Json change) async {
    final job = await _ask('start', {'room': room, 'change': change}) as Json?;
    if (job == null) return;
    final asked = job['change'] as Json;
    final answer = await _answer(() => service.askLink(job['link'] as String, admin: job['admin'] as String, change: asked));
    await _ask('done', {'room': room, 'change': asked, 'answer': answer});
  }

  /// Out of the list: nothing to delete, or no way to.
  Future<void> remove(String room) => _ask('remove', {'room': room});
}

CallLinks linksOf(GuildStore store) => CallLinks(store.guild.call, store.calls.service);

String _w(String word) => Pure.callLinkWords[word] as String;

/// Signal's call links: make one, join one by its link, or see to ours.
Future<void> showCallLinks(BuildContext context, GuildStore store) => showModalBottomSheet<void>(
      context: context,
      isScrollControlled: true,
      useSafeArea: true,
      backgroundColor: Palette.sidebar,
      builder: (_) => _LinksSheet(store: store, page: context),
    );

class _LinksSheet extends StatefulWidget {
  const _LinksSheet({required this.store, required this.page});
  final GuildStore store;

  /// Under the sheet: what a link opens over once this one's gone.
  final BuildContext page;
  @override
  State<_LinksSheet> createState() => _LinksSheetState();
}

class _LinksSheetState extends State<_LinksSheet> {
  GuildStore get store => widget.store;
  late final _links = linksOf(store);
  final _name = TextEditingController();
  final _paste = TextEditingController();
  List<Json> _ours = const [];
  bool _making = false;
  String? _error;
  late final StreamSubscription<Json> _changes;
  late final Timer _again;

  @override
  void initState() {
    super.initState();
    _changes = store.guild.changes.where((c) => c['type'] == 'call_links').listen((_) => _load());
    // While it's open: core says which are due.
    _again = Timer.periodic(const Duration(seconds: 15), (_) => _look());
    _load();
    _look();
  }

  @override
  void dispose() {
    _changes.cancel();
    _again.cancel();
    _name.dispose();
    _paste.dispose();
    super.dispose();
  }

  Future<void> _load() async {
    try {
      final l = await _links.list();
      if (mounted) setState(() => _ours = l);
    } catch (e) {
      debugPrint('call links: $e');
    }
  }

  Future<void> _look() async {
    if (!store.calls.service.available) return;
    try {
      await _links.readDue();
    } catch (e) {
      debugPrint('call links: $e');
    }
    // An expiry passes with nothing else to say so.
    await _load();
  }

  Future<void> _create() async {
    if (_making) return;
    setState(() {
      _making = true;
      _error = null;
    });
    try {
      final made = await _links.make(_name.text);
      if (!mounted) return;
      setState(() {
        _making = false;
        _name.clear();
      });
      await showCallLink(context, store, made.link['link'] as String, view: made.link, note: made.note);
    } catch (e) {
      if (mounted) {
        setState(() {
          _making = false;
          _error = '$e';
        });
      }
    }
  }

  void _open() {
    final link = _paste.text.trim();
    if (Pure.parseCallLink(link) == null) {
      setState(() => _error = _w('not_a_link'));
      return;
    }
    Navigator.pop(context);
    showCallLink(widget.page, store, link);
  }

  @override
  Widget build(BuildContext context) => Padding(
        padding: EdgeInsets.only(bottom: MediaQuery.of(context).viewInsets.bottom),
        child: ListView(shrinkWrap: true, padding: const EdgeInsets.fromLTRB(16, 16, 16, 24), children: [
          Text(_w('title'), style: TextStyle(fontSize: 19, fontWeight: FontWeight.w800, color: Palette.header)),
          const SizedBox(height: 4),
          Text(_w('about'), style: TextStyle(color: Palette.muted)),
          const SizedBox(height: 14),
          TextField(controller: _name, decoration: InputDecoration(labelText: _w('name')), onSubmitted: (_) => _create()),
          const SizedBox(height: 10),
          FilledButton.icon(
            style: FilledButton.styleFrom(minimumSize: const Size(0, 46)),
            icon: const Icon(Icons.add_link_rounded),
            label: Text(_w('create')),
            onPressed: _making ? null : _create,
          ),
          const Padding(padding: EdgeInsets.symmetric(vertical: 14), child: Divider(height: 1)),
          TextField(
            controller: _paste,
            decoration: InputDecoration(labelText: _w('join_with'), hintText: 'https://signal.link/call/#key=…'),
            onSubmitted: (_) => _open(),
          ),
          const SizedBox(height: 10),
          OutlinedButton.icon(
            style: OutlinedButton.styleFrom(minimumSize: const Size(0, 46)),
            icon: const Icon(Icons.call_rounded),
            label: Text(_w('open')),
            onPressed: _open,
          ),
          if (_error != null)
            Padding(padding: const EdgeInsets.only(top: 10), child: Text(_error!, style: TextStyle(color: Palette.danger))),
          const Padding(padding: EdgeInsets.symmetric(vertical: 14), child: Divider(height: 1)),
          Text(_w('yours'), style: TextStyle(fontSize: 15, fontWeight: FontWeight.w700, color: Palette.header)),
          if (_ours.isEmpty) Padding(padding: const EdgeInsets.only(top: 6), child: Text(_w('none'), style: TextStyle(color: Palette.muted))),
          for (final l in _ours)
            ListTile(
              key: ValueKey(l['room']),
              contentPadding: EdgeInsets.zero,
              leading: Icon(Icons.link_rounded, color: l['can_join'] == true ? Palette.green : Palette.muted),
              title: EmojiText(l['title'] as String,
                  store: store, maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(fontWeight: FontWeight.w600, color: Palette.header)),
              subtitle: Text(l['note'] as String, style: TextStyle(color: Palette.muted)),
              trailing: Icon(Icons.chevron_right_rounded, color: Palette.muted),
              onTap: () => showCallLink(context, store, l['link'] as String, view: l),
            ),
        ]),
      );
}

/// A call link: its name and state, Join and Copy; one of ours, also Rename,
/// Require admin approval and Delete. [view]: as core lists it, if it's
/// known already.
Future<void> showCallLink(BuildContext context, GuildStore store, String link, {Json? view, String? note}) => showModalBottomSheet<void>(
      context: context,
      isScrollControlled: true,
      useSafeArea: true,
      backgroundColor: Palette.sidebar,
      builder: (_) => _LinkSheet(store: store, link: link, view: view, note: note),
    );

class _LinkSheet extends StatefulWidget {
  const _LinkSheet({required this.store, required this.link, this.view, this.note});
  final GuildStore store;
  final String link;
  final Json? view;
  final String? note;
  @override
  State<_LinkSheet> createState() => _LinkSheetState();
}

class _LinkSheetState extends State<_LinkSheet> {
  GuildStore get store => widget.store;
  late final _links = linksOf(store);
  late Json? _view = widget.view;
  late String? _error = widget.note;
  final _name = TextEditingController();
  bool _renaming = false;
  bool _busy = false;
  late final StreamSubscription<Json> _changes;

  @override
  void initState() {
    super.initState();
    _changes = store.guild.changes.where((c) => c['type'] == 'call_links').listen((_) => _reload());
    if (_view == null) _read();
  }

  @override
  void dispose() {
    _changes.cancel();
    _name.dispose();
    super.dispose();
  }

  Future<void> _read() async {
    try {
      final v = await _links.read(widget.link);
      if (mounted) setState(() => _view = v);
    } catch (e) {
      if (mounted) setState(() => _error = '$e');
    }
  }

  /// One of ours, as core has it now.
  Future<void> _reload() async {
    final room = _view?['room'];
    try {
      final now = (await _links.list()).where((l) => l['room'] == room).firstOrNull;
      if (mounted && now != null) setState(() => _view = now);
    } catch (e) {
      debugPrint('call links: $e');
    }
  }

  Future<bool> _do(Future<void> Function() what) async {
    if (_busy) return false;
    setState(() {
      _busy = true;
      _error = null;
    });
    String? why;
    try {
      await what();
    } catch (e) {
      why = '$e';
    }
    if (!mounted) return why == null;
    setState(() {
      _busy = false;
      _error = why;
    });
    await _reload();
    return why == null;
  }

  Future<void> _save(Json v) async {
    // Turned down, what was typed stays, and the link its old name.
    if (await _do(() => _links.change(v['room'] as String, {'change': 'rename', 'name': _name.text})) && mounted) {
      setState(() => _renaming = false);
      store.calls.linkRenamed(v['room'] as String, _view!['title'] as String);
    }
  }

  Future<void> _delete(Json v) async {
    // For good and for everyone: core's question first.
    if (!await confirmAsk(context, store, Pure.deleteCallLinkConfirm(v['name'] as String))) return;
    if (await _do(() => _links.change(v['room'] as String, {'change': 'delete'})) && mounted) {
      Navigator.pop(context);
      store.showNotice(_w('deleted'));
    }
  }

  Future<void> _remove(Json v) async {
    if (await _do(() => _links.remove(v['room'] as String)) && mounted) Navigator.pop(context);
  }

  @override
  Widget build(BuildContext context) {
    final v = _view;
    final title = v?['title'] as String? ?? Pure.callLinkTitle('');
    final warning = v?['warning'] as String?;
    final small = OutlinedButton.styleFrom(minimumSize: const Size(0, 46));
    return SingleChildScrollView(
      padding: EdgeInsets.fromLTRB(16, 16, 16, 18 + MediaQuery.of(context).viewInsets.bottom),
      child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        Row(children: [
          CircleAvatar(radius: 22, backgroundColor: Palette.blurple, child: const Icon(Icons.link_rounded, color: Colors.white)),
          const SizedBox(width: 12),
          Expanded(
            child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
              EmojiText(title, store: store, style: TextStyle(fontSize: 18, fontWeight: FontWeight.w800, color: Palette.header)),
              if (v != null || _error == null) Text(v?['note'] as String? ?? _w('looking'), style: TextStyle(color: Palette.muted)),
            ]),
          ),
          if (v?['can_change'] == true && !_renaming)
            IconButton(
              tooltip: _w('rename'),
              icon: Icon(Icons.edit_rounded, color: Palette.header),
              onPressed: () => setState(() {
                _name.text = v!['name'] as String;
                _renaming = true;
              }),
            ),
        ]),
        if (warning != null) Padding(padding: const EdgeInsets.only(top: 10), child: Text(warning, style: TextStyle(color: Palette.text))),
        if (_error != null) Padding(padding: const EdgeInsets.only(top: 10), child: Text(_error!, style: TextStyle(color: Palette.danger))),
        if (v != null && _renaming) ...[
          const SizedBox(height: 12),
          Row(children: [
            Expanded(
              child: TextField(
                controller: _name,
                autofocus: true,
                decoration: InputDecoration(labelText: _w('rename_label')),
                onSubmitted: (_) => _save(v),
              ),
            ),
            const SizedBox(width: 10),
            FilledButton(onPressed: _busy ? null : () => _save(v), child: Text(_w('save'))),
          ]),
        ],
        const SizedBox(height: 12),
        Container(
          padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 10),
          decoration: BoxDecoration(color: Palette.input, borderRadius: BorderRadius.circular(8)),
          child: SelectableText(widget.link, style: TextStyle(color: Palette.text, fontSize: 12.5)),
        ),
        if (v?['can_change'] == true)
          SwitchListTile(
            contentPadding: EdgeInsets.zero,
            title: Text(_w('approval'), style: TextStyle(color: Palette.header)),
            subtitle: Text(_w('approval_about'), style: TextStyle(color: Palette.muted)),
            value: v!['approval'] == true,
            onChanged: _busy ? null : (on) => _do(() => _links.change(v['room'] as String, {'change': 'approval', 'on': on})),
          ),
        const SizedBox(height: 14),
        if (v == null || v['can_join'] == true)
          Row(children: [
            Expanded(
              child: OutlinedButton.icon(
                style: small,
                icon: const Icon(Icons.copy_rounded),
                label: Text(_w('copy')),
                onPressed: () => copyText(widget.link, '${_w('copied')}.', store.showNotice, what: Copying.link),
              ),
            ),
            const SizedBox(width: 10),
            Expanded(
              child: FilledButton.icon(
                style: FilledButton.styleFrom(backgroundColor: Palette.green, minimumSize: const Size(0, 46)),
                icon: const Icon(Icons.call_rounded),
                label: Text(_w('join')),
                onPressed: v == null
                    ? null
                    : () {
                        final page = Navigator.of(context, rootNavigator: true).context;
                        Navigator.popUntil(context, (r) => r is! ModalBottomSheetRoute);
                        joinCallLink(page, store, widget.link, title);
                      },
              ),
            ),
          ]),
        if (v?['can_delete'] == true || v?['can_remove'] == true) ...[
          const SizedBox(height: 10),
          if (v!['can_delete'] == true)
            OutlinedButton.icon(
              style: OutlinedButton.styleFrom(minimumSize: const Size(0, 46), foregroundColor: Palette.danger),
              icon: const Icon(Icons.delete_outline_rounded),
              label: Text(_w('delete')),
              onPressed: _busy ? null : () => _delete(v),
            ),
          if (v['can_remove'] == true)
            OutlinedButton.icon(
              style: small,
              icon: const Icon(Icons.playlist_remove_rounded),
              label: Text(_w('remove')),
              onPressed: _busy ? null : () => _remove(v),
            ),
        ],
      ]),
    );
  }
}
