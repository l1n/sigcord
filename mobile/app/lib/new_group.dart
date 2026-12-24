// New Group and Introduce (see DESIGN.md, Plain Signal groups, Starting
// one): one screen, since an introduction is a new group with a message in
// it. Whom it offers, its words, the suggested name and message, and
// making it once are core's (guild_core::new_group), the computer's too.

import 'dart:async';
import 'dart:io';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'attachments.dart' show NativeFiles;
import 'dms.dart' show PersonAvatar;
import 'emoji.dart' show EmojiText;
import 'native.dart' show NativeError;
import 'pure.dart';
import 'store.dart';
import 'theme.dart';

Future<void> showNewGroup(BuildContext context, GuildStore store) =>
    Navigator.of(context).push(MaterialPageRoute<void>(builder: (_) => NewGroupScreen(store: store)));

/// Introduce [name] ([aci]) to…: pick the other person, then confirm.
Future<void> showIntroduce(BuildContext context, GuildStore store, String aci, String name) =>
    Navigator.of(context).push(MaterialPageRoute<void>(builder: (_) => NewGroupScreen(store: store, introducing: aci, name: name)));

class NewGroupScreen extends StatefulWidget {
  const NewGroupScreen({super.key, required this.store, this.introducing, this.name = ''});
  final GuildStore store;

  /// Whom we're introducing; null for New Group.
  final String? introducing;
  final String name;
  @override
  State<NewGroupScreen> createState() => _NewGroupScreenState();
}

class _NewGroupScreenState extends State<NewGroupScreen> {
  GuildStore get store => widget.store;
  final search = TextEditingController();
  final username = TextEditingController();
  final name = TextEditingController();
  final message = TextEditingController();

  /// This form's, so however often it's sent it makes one group.
  String? key;

  /// Whom core offers for the search.
  List<Json>? people;
  List<Json> picked = [];

  /// What the username search said.
  String? lookup;
  bool finding = false;
  String? photo;

  /// New Group: the group we have with just those picked.
  Json? existing;

  /// Introduce, once both are picked: what's confirmed.
  Json? review;

  /// Introduce: post in the group we three have.
  bool inExisting = false;

  /// Why it didn't go (core's words).
  String? said;
  bool busy = false;
  int _ask = 0;
  int _existingAsk = 0;
  Timer? _debounce;

  List<String> get _without => [if (widget.introducing != null) widget.introducing!];

  @override
  void initState() {
    super.initState();
    if (widget.introducing == null) {
      store.guild.call('new_group_key').then((k) {
        if (mounted) setState(() => key = k as String?);
      });
    }
    _load();
  }

  @override
  void dispose() {
    _debounce?.cancel();
    for (final c in [search, username, name, message]) {
      c.dispose();
    }
    super.dispose();
  }

  static String _why(Object e) => e is NativeError ? e.text ?? e.message : '$e';

  Future<void> _load() async {
    final ask = ++_ask;
    try {
      final l = ((await store.guild.call('group_people', {'query': search.text, 'without': _without})) as List).cast<Json>();
      if (mounted && ask == _ask) setState(() => people = l);
    } catch (e) {
      if (mounted && ask == _ask) setState(() => said = _why(e));
    }
  }

  Future<void> _find() async {
    final q = username.text.trim();
    if (q.isEmpty || finding) return;
    setState(() {
      finding = true;
      lookup = null;
    });
    try {
      final found = await store.guild.call('find_group_person', {'query': q, 'without': _without}) as Json;
      if (!mounted) return;
      setState(() => lookup = found['notice'] as String?);
      final p = found['person'] as Json?;
      if (p != null) {
        username.clear();
        if (!picked.any((x) => x['aci'] == p['aci'])) await _toggle(p);
      }
    } catch (e) {
      if (mounted) setState(() => lookup = _why(e));
    } finally {
      if (mounted) setState(() => finding = false);
    }
  }

  /// Someone tapped: in or out of the new group, or whom to introduce to.
  Future<void> _toggle(Json p) async {
    if (busy) return;
    if (widget.introducing != null) return _review(p);
    setState(() {
      said = null;
      final without = picked.where((x) => x['aci'] != p['aci']).toList();
      picked = without.length == picked.length ? [...picked, p] : without;
      existing = null;
    });
    final ask = ++_existingAsk;
    if (picked.isEmpty) return;
    try {
      final e = await store.guild.call('existing_group', {'members': _picked}) as Json?;
      if (mounted && ask == _existingAsk) setState(() => existing = e);
    } catch (_) {}
  }

  List<String> get _picked => [for (final p in picked) p['aci'] as String];

  Future<void> _review(Json p) async {
    setState(() {
      busy = true;
      said = null;
    });
    try {
      final r = await store.guild.call('introduce_form', {'member': widget.introducing, 'other': p['aci']}) as Json;
      if (!mounted) return;
      setState(() {
        picked = [p];
        review = r;
        key = r['key'] as String;
        name.text = r['name'] as String;
        message.text = r['message'] as String;
        inExisting = r['existing'] != null;
      });
    } catch (e) {
      if (mounted) setState(() => said = _why(e));
    } finally {
      if (mounted) setState(() => busy = false);
    }
  }

  void _back() => setState(() {
        review = null;
        said = null;
        picked = [];
      });

  Future<void> _pickPhoto() async {
    final path = (await NativeFiles.pick(images: true))?.path;
    if (path != null && mounted) setState(() => photo = path);
  }

  /// Filled in enough to send (core checks the rest).
  bool get _ready {
    if (busy || key == null || picked.isEmpty) return false;
    final named = name.text.trim().isNotEmpty;
    return review != null ? message.text.trim().isNotEmpty && (named || inExisting) : named && widget.introducing == null;
  }

  /// The confirm: make it, and open it. The group is made whatever becomes
  /// of this screen, so what core says of it shows on the app.
  Future<void> _go() async {
    if (!_ready) return;
    setState(() {
      busy = true;
      said = null;
    });
    final existing = review?['existing'] as Json?;
    final there = inExisting ? existing!['group'] : null;
    try {
      final made = await store.guild.call('create_plain_group', {
        'key': key,
        'title': name.text,
        if (photo != null) 'photo': photo,
        'members': [..._without, ..._picked],
        if (review != null) 'message': message.text,
        if (there != null) 'existing': there,
      }) as Json;
      final notice = made['notice'] as String?;
      if (notice != null) store.showNotice(notice);
      if (mounted) await _open(made['group'] as String);
    } catch (e) {
      if (mounted) {
        setState(() {
          busy = false;
          said = _why(e);
        });
      } else {
        store.showNotice(_why(e));
      }
    }
  }

  /// Go to the chat, over whatever screens led here.
  Future<void> _open(String group) async {
    Navigator.of(context).popUntil((r) => r.isFirst);
    await store.run(() => store.openGroup(group));
  }

  Widget _label(String text) => Padding(
        padding: const EdgeInsets.fromLTRB(16, 12, 16, 4),
        child: Text(text, style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted)),
      );

  Widget _nameRow(Map<String, dynamic> w) => Padding(
        padding: const EdgeInsets.fromLTRB(16, 8, 16, 0),
        child: Row(children: [
          IconButton(
            key: const ValueKey('new-group-photo'),
            tooltip: w[photo == null ? 'photo' : 'change_photo'] as String,
            iconSize: 40,
            onPressed: _pickPhoto,
            icon: photo == null
                ? CircleAvatar(radius: 22, backgroundColor: Palette.input, child: Icon(Icons.add_a_photo_outlined, size: 20, color: Palette.muted))
                : CircleAvatar(radius: 22, backgroundImage: FileImage(File(photo!))),
          ),
          const SizedBox(width: 8),
          Expanded(
            child: TextField(
              key: const ValueKey('new-group-name'),
              controller: name,
              decoration: InputDecoration(hintText: w['name'] as String, isDense: true),
              onChanged: (_) => setState(() {}),
            ),
          ),
          if (photo != null)
            IconButton(
              tooltip: w['remove_photo'] as String,
              icon: Icon(Icons.close_rounded, color: Palette.muted),
              onPressed: () => setState(() => photo = null),
            ),
        ]),
      );

  /// The search, the username box and whom it offers.
  List<Widget> _picker(Map<String, dynamic> w) {
    final nm = Pure.newMessageWords;
    final list = people;
    return [
      Padding(
        padding: const EdgeInsets.fromLTRB(16, 12, 16, 0),
        child: TextField(
          key: const ValueKey('new-group-search'),
          controller: search,
          decoration: InputDecoration(hintText: w['search'] as String, prefixIcon: const Icon(Icons.search), isDense: true),
          onChanged: (_) {
            _debounce?.cancel();
            _debounce = Timer(const Duration(milliseconds: 150), _load);
          },
        ),
      ),
      _label(nm['not_in_contacts'] as String),
      Padding(
        padding: const EdgeInsets.symmetric(horizontal: 16),
        child: TextField(
          key: const ValueKey('new-group-username'),
          controller: username,
          autocorrect: false,
          enableSuggestions: false,
          keyboardType: TextInputType.emailAddress,
          textInputAction: TextInputAction.search,
          decoration: InputDecoration(
            hintText: nm['username'] as String,
            prefixIcon: const Icon(Icons.alternate_email_rounded),
            isDense: true,
            suffixIcon: finding
                ? const Padding(padding: EdgeInsets.all(12), child: SizedBox(width: 16, height: 16, child: CircularProgressIndicator(strokeWidth: 2)))
                : IconButton(tooltip: nm['find'] as String, icon: const Icon(Icons.arrow_forward_rounded), onPressed: _find),
          ),
          onChanged: (_) {
            if (lookup != null) setState(() => lookup = null);
          },
          onSubmitted: (_) => _find(),
        ),
      ),
      if (lookup != null)
        Padding(
          padding: const EdgeInsets.fromLTRB(20, 6, 16, 0),
          child: Text(lookup!, style: TextStyle(fontSize: 12.5, color: Palette.danger)),
        ),
      const SizedBox(height: 8),
      if (list != null && list.isEmpty)
        Padding(
          padding: const EdgeInsets.all(24),
          child: Text(w['empty'] as String, textAlign: TextAlign.center, style: TextStyle(color: Palette.muted)),
        ),
      for (final p in list ?? const <Json>[])
        ListTile(
          key: ValueKey('new-group-${p['aci']}'),
          leading: PersonAvatar(store: store, name: p['name'] as String, seed: p['aci'] as String, radius: 18),
          title: EmojiText(p['name'] as String, store: store),
          trailing: widget.introducing != null
              ? null
              : _picked.contains(p['aci'])
                  ? Icon(Icons.check_circle_rounded, color: Palette.accent)
                  : Icon(Icons.circle_outlined, color: Palette.muted),
          onTap: () => _toggle(p),
        ),
    ];
  }

  @override
  Widget build(BuildContext context) {
    final w = Pure.newGroupWords;
    final r = review;
    final there = r?['existing'] as Json?;
    final go = w[r == null ? (busy ? 'creating' : 'create') : (busy ? 'introducing' : 'introduce')] as String;
    final e = existing;
    return PopScope(
      // Back from the confirm: to picking again.
      canPop: r == null,
      onPopInvokedWithResult: (popped, _) {
        if (!popped && !busy) _back();
      },
      child: Scaffold(
        appBar: AppBar(
          title: EmojiText(
              r?['title'] as String? ?? (widget.introducing == null ? w['new_group'] as String : Pure.introduceTitle(widget.name)),
              store: store,
              maxLines: 1,
              overflow: TextOverflow.ellipsis),
        ),
        body: SafeArea(
          child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
            Expanded(
              child: ListView(key: const ValueKey('new-group-list'), children: [
                if (r != null) ...[
                  if (there != null)
                    CheckboxListTile(
                      key: const ValueKey('introduce-existing'),
                      controlAffinity: ListTileControlAffinity.leading,
                      value: inExisting,
                      title: EmojiText(there['label'] as String, store: store),
                      onChanged: busy ? null : (v) => setState(() => inExisting = v == true),
                    ),
                  _label(w['message'] as String),
                  Padding(
                    padding: const EdgeInsets.symmetric(horizontal: 16),
                    child: TextField(
                      key: const ValueKey('introduce-message'),
                      controller: message,
                      minLines: 2,
                      maxLines: 6,
                      textCapitalization: TextCapitalization.sentences,
                      onChanged: (_) => setState(() {}),
                    ),
                  ),
                  if (!inExisting) ...[
                    _nameRow(w),
                    Padding(
                      padding: const EdgeInsets.fromLTRB(16, 12, 16, 0),
                      child: Text(r['note'] as String, style: TextStyle(fontSize: 13, color: Palette.muted)),
                    ),
                  ],
                ] else ...[
                  if (widget.introducing == null) ...[
                    Padding(
                      padding: const EdgeInsets.fromLTRB(16, 12, 16, 0),
                      child: Text(w['intro'] as String, style: TextStyle(fontSize: 12.5, color: Palette.muted)),
                    ),
                    _nameRow(w),
                    // Always a child, so the first pick doesn't move the search
                    // box to another slot, closing its keyboard.
                    if (picked.isEmpty)
                      const SizedBox.shrink()
                    else
                      Padding(
                        padding: const EdgeInsets.fromLTRB(16, 8, 16, 0),
                        child: Wrap(spacing: 6, runSpacing: 4, children: [
                          for (final p in picked)
                            InputChip(
                              backgroundColor: Palette.input,
                              label: EmojiText(p['name'] as String, store: store),
                              onDeleted: () => _toggle(p),
                            ),
                        ]),
                      ),
                  ],
                  ..._picker(w),
                ],
              ]),
            ),
            if (e != null && r == null)
              ListTile(
                key: const ValueKey('new-group-existing'),
                title: EmojiText(e['label'] as String, store: store, style: TextStyle(fontSize: 13.5, color: Palette.text)),
                trailing: TextButton(onPressed: () => _open(e['group'] as String), child: Text(w['open_existing'] as String)),
              ),
            if (said != null)
              Padding(
                padding: const EdgeInsets.fromLTRB(16, 8, 16, 0),
                child: Text(said!, key: const ValueKey('new-group-said'), style: TextStyle(color: Palette.danger)),
              ),
            if (r != null || widget.introducing == null)
              Padding(
                padding: const EdgeInsets.fromLTRB(16, 8, 16, 12),
                child: FilledButton(key: const ValueKey('new-group-go'), onPressed: _ready ? _go : null, child: Text(go)),
              )
            else if (busy)
              const LinearProgressIndicator(),
          ]),
        ),
      ),
    );
  }
}
