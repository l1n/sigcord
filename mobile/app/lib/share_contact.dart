// The attach sheet's Contact (docs/design/contact-cards.md): whom, from the
// people Signal knows, the phone's own picker, or typed in; then what of
// theirs goes, with the card as they'll get it. The list, the rows, the
// preview and every word are core's (guild_core::share_contact), the
// computer's too.

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'dms.dart';
import 'emoji.dart';
import 'pure.dart';
import 'reply_privately.dart' show replyRef;
import 'special.dart';
import 'store.dart';
import 'theme.dart';

const _files = MethodChannel('signal_guilds/files');

/// Share a contact in the open chat, or in [thread] of [server], in reply
/// to the message being replied to there, if one is: it's [replied] once
/// core has it.
Future<void> showShareContact(BuildContext context, GuildStore store, {String? server, Json? thread, Json? reply, void Function(Json reply)? replied}) =>
    Navigator.of(context).push(MaterialPageRoute<void>(
      builder: (_) => ShareContactScreen(
        store: store,
        to: {
          'group': thread == null ? store.group : thread['group'],
          if (thread != null) ...{'server': server, 'thread': thread['id']},
          if (reply != null) 'reply_to': replyRef(reply),
        },
        onSent: reply == null ? null : () => replied?.call(reply),
      ),
    ));

/// Whom: the first page.
class ShareContactScreen extends StatefulWidget {
  const ShareContactScreen({super.key, required this.store, required this.to, this.onSent});
  final GuildStore store;

  /// Where it goes: {group}, with {server, thread} for a thread's, and
  /// {reply_to}. The chat it was opened from, whatever's open by the time
  /// it's sent.
  final Json to;

  /// Core has it, this page closed by then or not.
  final VoidCallback? onSent;
  @override
  State<ShareContactScreen> createState() => _ShareContactScreenState();
}

class _ShareContactScreenState extends State<ShareContactScreen> {
  final _query = TextEditingController();
  List<Json>? _people;
  bool _busy = false;
  Json get _words => Pure.shareContactWords;

  @override
  void initState() {
    super.initState();
    unawaited(_load());
  }

  @override
  void dispose() {
    _query.dispose();
    super.dispose();
  }

  Future<void> _load() async {
    final asked = _query.text;
    List<Json> people;
    try {
      people = ((await widget.store.guild.call('shareable_people', {'query': asked})) as List).cast<Json>();
    } catch (e) {
      people = const [];
      _say(e);
    }
    // Unless they've typed on since.
    if (mounted && _query.text == asked) setState(() => _people = people);
  }

  void _say(Object e) {
    if (mounted) ScaffoldMessenger.maybeOf(context)?.showSnackBar(SnackBar(content: Text('$e'), backgroundColor: Palette.danger));
  }

  /// The form, from what [draft] gives (null: nobody picked after all).
  /// Sent, this page goes with it.
  Future<void> _begin(Future<Json?> Function() draft) async {
    if (_busy) return;
    setState(() => _busy = true);
    try {
      final d = await draft();
      if (d == null || !mounted) return;
      final sent = await Navigator.of(context).push(MaterialPageRoute<bool>(builder: (_) => ShareContactForm(store: widget.store, to: widget.to, draft: d, onSent: widget.onSent)));
      if (sent == true && mounted) Navigator.of(context).pop();
    } catch (e) {
      _say(e);
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<Json?> _person(String aci) async => ((await widget.store.guild.call('contact_draft', {'aci': aci})) as Map).cast<String, dynamic>();

  /// The system's own picker: it shows its list and hands over the one
  /// picked, so there's no permission to ask (ContactPicker.kt,
  /// ContactPicker.swift).
  Future<Json?> _device() async {
    try {
      final card = await _files.invokeMapMethod<String, dynamic>('pickContact');
      return card == null ? null : Pure.shareContactPicked(card);
    } on PlatformException catch (e) {
      throw e.message ?? e.code;
    }
  }

  Widget _way(String key, IconData icon, String title, String note, Future<Json?> Function() draft) => ListTile(
        key: ValueKey(key),
        enabled: !_busy,
        leading: CircleAvatar(radius: 18, backgroundColor: Palette.input, child: Icon(icon, size: 20, color: Palette.text)),
        title: Text(title),
        subtitle: Text(note),
        onTap: () => _begin(draft),
      );

  @override
  Widget build(BuildContext context) {
    final people = _people;
    return Scaffold(
      appBar: AppBar(title: Text(_words['pick'] as String)),
      body: SafeArea(
        child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 8, 16, 4),
            child: TextField(
              key: const ValueKey('share-contact-search'),
              controller: _query,
              decoration: InputDecoration(hintText: _words['search'] as String, prefixIcon: const Icon(Icons.search), isDense: true),
              onChanged: (_) => _load(),
            ),
          ),
          Expanded(
            child: ListView(children: [
              _way('share-contact-device', Icons.contacts_outlined, _words['device'] as String, _words['device_note'] as String, _device),
              _way('share-contact-type', Icons.edit_outlined, _words['type_in'] as String, _words['type_in_note'] as String, () async => <String, dynamic>{}),
              Divider(height: 1, color: Palette.rail),
              if (people != null && people.isEmpty)
                Padding(
                  padding: const EdgeInsets.all(32),
                  child: Text(_words['nobody'] as String, textAlign: TextAlign.center, style: TextStyle(color: Palette.muted)),
                ),
              for (final p in people ?? const <Json>[])
                ListTile(
                  key: ValueKey('share-contact-${p['aci']}'),
                  enabled: !_busy,
                  leading: PersonAvatar(store: widget.store, name: p['name'] as String, seed: p['aci'] as String, radius: 18),
                  title: EmojiText(p['name'] as String, store: widget.store),
                  subtitle: p['number'] == null || p['number'] == p['name'] ? null : Text(p['number'] as String),
                  onTap: () => _begin(() => _person(p['aci'] as String)),
                ),
            ]),
          ),
        ]),
      ),
    );
  }
}

/// What goes: the second page. Pops true once it's sent.
class ShareContactForm extends StatefulWidget {
  const ShareContactForm({super.key, required this.store, required this.to, required this.draft, this.onSent});
  final GuildStore store;
  final Json to;
  final VoidCallback? onSent;

  /// Core's Draft; empty for someone typed in.
  final Json draft;
  @override
  State<ShareContactForm> createState() => _ShareContactFormState();
}

class _ShareContactFormState extends State<ShareContactForm> {
  late final Json _draft = {...widget.draft};
  late final _boxes = {for (final k in const ['name', 'number', 'email']) k: TextEditingController(text: _draft[k] as String? ?? '')};
  bool _busy = false;

  /// Why it didn't go.
  String? _said;
  Json get _words => Pure.shareContactWords;

  @override
  void dispose() {
    for (final c in _boxes.values) {
      c.dispose();
    }
    super.dispose();
  }

  void _tick(int i, bool on) => setState(() {
        final fields = (_draft['fields'] as List).cast<Map>().map((f) => {...f}).toList();
        fields[i]['on'] = on;
        _draft['fields'] = fields;
      });

  Future<void> _send() async {
    setState(() {
      _busy = true;
      _said = null;
    });
    try {
      final sent = widget.onSent;
      await widget.store.shareContact(widget.to, _draft);
      sent?.call();
      if (mounted) Navigator.of(context).pop(true);
    } catch (e) {
      if (mounted) setState(() => _said = '$e');
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Widget _box(String key, String words, {TextInputType? keyboard, TextCapitalization caps = TextCapitalization.none, bool focus = false}) => TextField(
        key: ValueKey('share-contact-$key'),
        controller: _boxes[key],
        autofocus: focus,
        keyboardType: keyboard,
        textCapitalization: caps,
        autocorrect: false,
        maxLength: _words['${key}_max'] as int,
        decoration: InputDecoration(labelText: words, counterText: ''),
        onChanged: (v) => setState(() {
          _draft[key] = v;
          _said = null;
        }),
      );

  @override
  Widget build(BuildContext context) {
    final v = Pure.shareContactView(_draft);
    final rows = (v['rows'] as List).cast<Map>();
    final refused = v['refused'] as String?;
    final why = _said ?? refused;
    Widget heading(String s) => Padding(
          padding: const EdgeInsets.only(top: 18, bottom: 4),
          child: Text(s, style: TextStyle(fontSize: 13, fontWeight: FontWeight.w700, color: Palette.muted)),
        );
    return Scaffold(
      appBar: AppBar(title: Text(_words['title'] as String)),
      body: SafeArea(
        child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
          Expanded(
            child: ListView(padding: const EdgeInsets.fromLTRB(16, 8, 16, 16), children: [
              Text(_words['note'] as String, style: TextStyle(color: Palette.muted)),
              const SizedBox(height: 18),
              _box('name', _words['name'] as String, caps: TextCapitalization.words, focus: rows.isEmpty),
              if (rows.isNotEmpty) heading(_words['choose'] as String),
              for (final (i, r) in rows.indexed)
                CheckboxListTile(
                  key: ValueKey('share-contact-tick-${r['kind']}-$i'),
                  contentPadding: EdgeInsets.zero,
                  controlAffinity: ListTileControlAffinity.leading,
                  title: Text(r['title'] as String),
                  subtitle: Text(r['note'] as String),
                  value: r['on'] == true,
                  onChanged: _busy ? null : (on) => _tick(i, on == true),
                ),
              const SizedBox(height: 8),
              _box('number', _words['number'] as String, keyboard: TextInputType.phone),
              const SizedBox(height: 8),
              _box('email', _words['email'] as String, keyboard: TextInputType.emailAddress),
              heading(_words['preview'] as String),
              // As it'll look there; its buttons do nothing here.
              IgnorePointer(
                child: Align(
                  alignment: Alignment.centerLeft,
                  child: ContactCard(store: widget.store, c: (v['preview'] as Map).cast<String, dynamic>(), photoOf: v['photo'] as String?),
                ),
              ),
            ]),
          ),
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 4, 16, 12),
            child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
              if (why != null)
                Padding(
                  padding: const EdgeInsets.only(bottom: 8),
                  child: Text(why, key: const ValueKey('share-contact-why'), style: TextStyle(color: _said != null ? Palette.danger : Palette.muted)),
                ),
              FilledButton(
                key: const ValueKey('share-contact-send'),
                onPressed: _busy || refused != null ? null : _send,
                child: Text(_words['send'] as String),
              ),
            ]),
          ),
        ]),
      ),
    );
  }
}
