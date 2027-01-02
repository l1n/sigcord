// Create sticker pack (DESIGN.md, Making sticker packs): the packs being
// made, one pack open, and one sticker being edited. Every word and every
// picture is asked of core (guild-ffi's sticker_maker.rs), so the phone
// makes the same stickers as the Mac; Remove background is core's model
// too, its file copied out of the app's assets the first time.

import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:flutter/services.dart' show rootBundle;
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'attachments.dart' show NativeFiles;
import 'copied.dart';
import 'emoji.dart' show showEmojiPicker;
import 'mod_reason.dart' show confirmAsk;
import 'my_profile.dart' show CoreCall, PhotoCropScreen;
import 'native.dart' show NativeError;
import 'sticker_pack.dart' show showStickerPack;
import 'store.dart' show GuildStore, Json;
import 'theme.dart';
import 'pure.dart';

/// What the maker needs from the app: core's calls and the phone's pickers
/// (tests pass fakes).
class MakerHost {
  const MakerHost({required this.call, required this.callApart, required this.pickPicture, required this.pickEmoji, required this.model, required this.confirm, required this.openPack});
  final CoreCall call;

  /// For Remove background: seconds of work, on an isolate of its own.
  final CoreCall callApart;

  /// The system's photo picker: a file's path, or null.
  final Future<String?> Function() pickPicture;

  /// The emoji picker: a standard emoji, or null.
  final Future<String?> Function(BuildContext context) pickEmoji;

  /// The model's file for a name, ready for core to open; null: none.
  final Future<String?> Function(String file) model;

  /// Asks one of core's questions (a `Confirm`): true to go ahead.
  final Future<bool> Function(BuildContext context, Json question) confirm;

  /// Opens a published pack ({pack_id, pack_key}) in the pack view.
  final Future<void> Function(BuildContext context, Json pack) openPack;
}

MakerHost makerHostFor(GuildStore store) => MakerHost(
      call: store.guild.call,
      callApart: store.guild.callApart,
      pickPicture: () async => (await NativeFiles.pick(images: true))?.path,
      pickEmoji: (context) async => (await showEmojiPicker(context, store, customs: false))?.text,
      model: cutoutModel,
      confirm: (context, q) => confirmAsk(context, store, q),
      openPack: (context, pack) => showStickerPack(context, store, pack, here: false),
    );

Future<void> showStickerMaker(BuildContext context, GuildStore store) =>
    Navigator.of(context).push(MaterialPageRoute(builder: (_) => StickerDraftsScreen(host: makerHostFor(store))));

final _models = <String, Future<String?>>{};

/// Remove background's model as a file core can open: Android keeps
/// assets inside the APK, so it's copied out once (to the app's own temp
/// folder) and then reused, or copied again if the system cleared it.
Future<String?> cutoutModel(String file) async {
  final made = await _models[file];
  if (made != null && await File(made).exists()) return made;
  _models.remove(file);
  return _models[file] ??= _copyModel(file);
}

Future<String?> _copyModel(String file) async {
  try {
    final data = await rootBundle.load('assets/cutout/$file');
    final dir = Directory('${await NativeFiles.tempDir()}/cutout');
    final out = File('${dir.path}/$file');
    if (await out.exists() && await out.length() == data.lengthInBytes) return out.path;
    await dir.create(recursive: true);
    final part = File('${out.path}.part');
    await part.writeAsBytes(data.buffer.asUint8List(data.offsetInBytes, data.lengthInBytes), flush: true);
    await part.rename(out.path);
    return out.path;
  } catch (_) {
    _models.remove(file);
    return null;
  }
}

String _said(Object e) => e is NativeError ? (e.text ?? e.message) : '$e';

Uint8List _bytes(dynamic b64) => base64Decode(b64 as String);

/// What's being done, or what was said, under the screen: always in view.
Widget? _status(String? busy, (String, bool)? said) {
  final t = busy ?? said?.$1;
  if (t == null) return null;
  return SafeArea(
    child: Container(
      color: Palette.sidebar,
      padding: const EdgeInsets.fromLTRB(16, 10, 16, 10),
      child: Row(children: [
        if (busy != null) ...[const SizedBox.square(dimension: 16, child: CircularProgressIndicator(strokeWidth: 2)), const SizedBox(width: 10)],
        Expanded(child: Text(t, style: TextStyle(fontSize: 13, color: busy == null && said!.$2 ? Palette.danger : Palette.muted))),
      ]),
    ),
  );
}

/// The packs being made and made, and New pack.
class StickerDraftsScreen extends StatefulWidget {
  const StickerDraftsScreen({super.key, required this.host});
  final MakerHost host;
  @override
  State<StickerDraftsScreen> createState() => _StickerDraftsScreenState();
}

class _StickerDraftsScreenState extends State<StickerDraftsScreen> {
  Json? list;
  String? error;

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    try {
      final l = await widget.host.call('maker_drafts') as Json;
      if (mounted) setState(() => list = l);
    } catch (e) {
      if (mounted) setState(() => error = _said(e));
    }
  }

  Future<void> _open(String id) async {
    await Navigator.of(context).push(MaterialPageRoute(builder: (_) => StickerPackScreen(host: widget.host, draft: id, modelFile: list?['model_file'] as String? ?? '')));
    await _load();
  }

  Future<void> _new() async {
    try {
      final v = await widget.host.call('maker_new') as Json;
      await _open(v['id'] as String);
    } catch (e) {
      setState(() => error = _said(e));
    }
  }

  Future<void> _delete(Json d) async {
    if (!await widget.host.confirm(context, d['delete'] as Json)) return;
    try {
      await widget.host.call('maker_delete', {'draft': d['id']});
    } catch (_) {}
    await _load();
  }

  @override
  Widget build(BuildContext context) {
    final l = list;
    final drafts = [for (final d in (l?['drafts'] as List? ?? const [])) d as Json];
    return Scaffold(
      backgroundColor: Palette.chat,
      appBar: AppBar(title: Text(l?['heading'] as String? ?? ''), backgroundColor: Palette.sidebar),
      floatingActionButton: l == null
          ? null
          : FloatingActionButton.extended(
              key: const ValueKey('maker new'),
              onPressed: _new,
              icon: const Icon(Icons.add_rounded),
              label: Text(l['new_label'] as String),
            ),
      body: ListView(padding: const EdgeInsets.only(bottom: 96), children: [
        if (l != null)
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 16, 16, 8),
            child: Text(l['note'] as String, style: TextStyle(color: Palette.muted)),
          ),
        if (error != null) Padding(padding: const EdgeInsets.all(16), child: Text(error!, style: TextStyle(color: Palette.danger))),
        if (l != null && drafts.isEmpty) Padding(padding: const EdgeInsets.all(16), child: Text(l['empty'] as String, style: TextStyle(color: Palette.faint))),
        for (final d in drafts)
          ListTile(
            key: ValueKey('maker draft ${d['id']}'),
            leading: SizedBox.square(
              dimension: 44,
              child: d['cover'] == null ? null : _CorePicture(host: widget.host, draft: d['id'] as String, sticker: d['cover'] as String, px: 152, edit: null),
            ),
            title: Text(d['heading'] as String),
            subtitle: Text(d['line'] as String),
            trailing: IconButton(key: ValueKey('maker delete ${d['id']}'), tooltip: (d['delete'] as Json)['action'] as String, icon: Icon(Icons.delete_outline_rounded, color: Palette.danger), onPressed: () => _delete(d)),
            onTap: () => _open(d['id'] as String),
          ),
      ]),
    );
  }
}

/// A sticker as core makes it (maker_preview), at `px` pixels.
class _CorePicture extends StatefulWidget {
  const _CorePicture({required this.host, required this.draft, required this.sticker, required this.px, required this.edit});
  final MakerHost host;
  final String draft;
  final String sticker;
  final int px;

  /// The choices to show (the sticker's own if null): a new one is made
  /// when they change.
  final Json? edit;
  @override
  State<_CorePicture> createState() => _CorePictureState();
}

class _CorePictureState extends State<_CorePicture> {
  Uint8List? png;
  String key = '';

  @override
  void didUpdateWidget(_CorePicture old) {
    super.didUpdateWidget(old);
    _want();
  }

  @override
  void initState() {
    super.initState();
    _want();
  }

  Future<void> _want() async {
    final k = '${widget.draft} ${widget.sticker} ${widget.px} ${jsonEncode(widget.edit)}';
    if (k == key) return;
    key = k;
    try {
      final b = _bytes(await widget.host.call('maker_preview', {
        'draft': widget.draft,
        'sticker': widget.sticker,
        'px': widget.px,
        if (widget.edit != null) 'edit': widget.edit,
      }));
      if (mounted && key == k) setState(() => png = b);
    } catch (_) {}
  }

  @override
  Widget build(BuildContext context) => png == null ? const SizedBox.shrink() : Image.memory(png!, gaplessPlayback: true, fit: BoxFit.contain);
}

/// One pack: its title and author, its stickers in order, what it still
/// needs, and Publish; once published, its link and the servers to add it to.
class StickerPackScreen extends StatefulWidget {
  const StickerPackScreen({super.key, required this.host, required this.draft, required this.modelFile});
  final MakerHost host;
  final String draft;
  final String modelFile;
  @override
  State<StickerPackScreen> createState() => _StickerPackScreenState();
}

class _StickerPackScreenState extends State<StickerPackScreen> {
  Json? view;
  List<Json> servers = const [];
  final title = TextEditingController();
  final author = TextEditingController();
  String? busy;
  (String, bool)? said;

  MakerHost get host => widget.host;
  Json get labels => view!['labels'] as Json;

  @override
  void initState() {
    super.initState();
    _load();
  }

  @override
  void dispose() {
    title.dispose();
    author.dispose();
    super.dispose();
  }

  Future<void> _load() async {
    try {
      final v = await host.call('maker_open', {'draft': widget.draft}) as Json;
      title.text = v['title'] as String;
      author.text = v['author'] as String;
      _show(v);
    } catch (e) {
      setState(() => said = (_said(e), true));
    }
  }

  /// The view drawn. The fields keep what's typed: an answer to an
  /// earlier keystroke mustn't put old text back.
  void _show(Json v) {
    if (!mounted) return;
    setState(() => view = v);
    if (v['locked'] == true) _servers();
  }

  Future<void> _servers() async {
    try {
      final s = await host.call('maker_servers', {'draft': widget.draft}) as List;
      if (mounted) setState(() => servers = [for (final x in s) x as Json]);
    } catch (_) {}
  }

  Future<void> change(Json c) async {
    try {
      _show(await host.call('maker_change', {'draft': widget.draft, 'change': c}) as Json);
      if (mounted) setState(() => said = null);
    } catch (e) {
      if (mounted) setState(() => said = (_said(e), true));
    }
  }

  Future<void> _add() async {
    final String? path;
    try {
      path = await host.pickPicture();
    } catch (e) {
      if (mounted) setState(() => said = (_said(e), true));
      return;
    }
    if (path == null || !mounted) return;
    setState(() => busy = labels['adding'] as String);
    try {
      final r = await host.call('maker_add', {'draft': widget.draft, 'paths': [path]}) as Json;
      final failed = [for (final f in r['failed'] as List) (f as Json)['text'] as String];
      _show(r['view'] as Json);
      setState(() => said = failed.isEmpty ? null : (failed.join('\n'), true));
    } catch (e) {
      setState(() => said = (_said(e), true));
    }
    if (mounted) setState(() => busy = null);
  }

  Future<void> _publish() async {
    setState(() {
      busy = labels['publishing'] as String;
      said = null;
    });
    try {
      final v = await host.call('maker_publish', {'draft': widget.draft}) as Json;
      _show(v);
      setState(() {
        said = ((v['published'] as Json)['note'] as String, false);
        busy = null;
      });
      // The new pack, as everyone will see it; closing it comes back
      // here, to add it to servers.
      if (mounted) await host.openPack(context, (v['published'] as Json)['pack'] as Json);
    } catch (e) {
      setState(() => said = (_said(e), true));
    }
    if (mounted) setState(() => busy = null);
  }

  Future<void> _toServer(Json s) async {
    try {
      await host.call('maker_add_to_server', {'draft': widget.draft, 'server': s['id']});
    } catch (e) {
      setState(() => said = (_said(e), true));
    }
    await _servers();
  }

  Future<void> _edit(Json s) async {
    await Navigator.of(context).push(MaterialPageRoute(builder: (_) => _StickerEditScreen(pack: this, sticker: s['id'] as String)));
  }

  @override
  Widget build(BuildContext context) {
    final v = view;
    if (v == null) {
      return Scaffold(backgroundColor: Palette.chat, appBar: AppBar(backgroundColor: Palette.sidebar), body: said == null ? null : Center(child: Text(said!.$1)));
    }
    final l = labels;
    final locked = v['locked'] == true;
    final stickers = [for (final s in v['stickers'] as List) s as Json];
    final published = v['published'] as Json?;
    Widget head(String t, {String? right}) => Padding(
          padding: const EdgeInsets.fromLTRB(16, 16, 16, 6),
          child: Row(children: [
            Expanded(child: Text(Pure.capitals(t), style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted))),
            if (right != null) Text(right, style: TextStyle(fontSize: 12, color: Palette.faint)),
          ]),
        );
    return Scaffold(
      backgroundColor: Palette.chat,
      appBar: AppBar(title: Text(v['heading'] as String), backgroundColor: Palette.sidebar),
      bottomNavigationBar: _status(busy, said),
      body: ListView(padding: const EdgeInsets.only(bottom: 32), children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(16, 12, 16, 0),
          child: TextField(
            key: const ValueKey('maker title'),
            controller: title,
            enabled: !locked,
            maxLength: v['title_max'] as int,
            decoration: InputDecoration(labelText: l['title'] as String, hintText: l['title_hint'] as String),
            onChanged: (t) => change({'change': 'title', 'title': t}),
          ),
        ),
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: 16),
          child: TextField(
            key: const ValueKey('maker author'),
            controller: author,
            enabled: !locked,
            maxLength: v['author_max'] as int,
            decoration: InputDecoration(labelText: l['author'] as String),
            onChanged: (t) => change({'change': 'author', 'author': t}),
          ),
        ),
        head(Pure.chat('stickers', 'stickers'), right: v['count'] as String),
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: 12),
          child: Wrap(spacing: 8, runSpacing: 8, children: [
            for (final s in stickers)
              Semantics(button: true, label: s['spoken'] as String? ?? '', excludeSemantics: true, onTap: () => _edit(s), child: InkWell(
                key: ValueKey('maker tile ${s['id']}'),
                onTap: () => _edit(s),
                borderRadius: BorderRadius.circular(8),
                child: Container(
                  width: 76,
                  height: 76,
                  decoration: BoxDecoration(color: Palette.rail, borderRadius: BorderRadius.circular(8)),
                  child: Stack(children: [
                    Positioned.fill(
                        child: Padding(
                            padding: const EdgeInsets.all(4),
                            child: _CorePicture(host: host, draft: widget.draft, sticker: s['id'] as String, px: 152, edit: s['edit'] as Json))),
                    Positioned(left: 4, bottom: 2, child: Text('${s['number']}', style: TextStyle(fontSize: 11, color: Palette.faint))),
                    if ((s['emoji'] as List).isNotEmpty) Positioned(right: 4, top: 2, child: Text((s['emoji'] as List).first as String, style: const TextStyle(fontSize: 14))),
                    if (s['cover'] == true) Positioned(right: 4, bottom: 2, child: Icon(Icons.star_rounded, size: 14, color: Palette.accent)),
                    if (s['problem'] != null)
                      Positioned(left: 4, top: 4, child: Container(width: 8, height: 8, decoration: BoxDecoration(color: Palette.danger, shape: BoxShape.circle))),
                  ]),
                ),
              )),
            if (v['can_add'] == true)
              Semantics(button: true, child: InkWell(
                key: const ValueKey('maker add'),
                onTap: busy == null ? _add : null,
                borderRadius: BorderRadius.circular(8),
                child: Container(
                  width: 76,
                  height: 76,
                  decoration: BoxDecoration(border: Border.all(color: Palette.divider), borderRadius: BorderRadius.circular(8)),
                  child: Column(mainAxisAlignment: MainAxisAlignment.center, children: [
                    Icon(Icons.add_photo_alternate_outlined, color: Palette.muted),
                    Text(l['add'] as String, textAlign: TextAlign.center, style: TextStyle(fontSize: 10.5, color: Palette.muted)),
                  ]),
                ),
              )),
          ]),
        ),
        if (stickers.isEmpty) Padding(padding: const EdgeInsets.all(16), child: Text(l['empty'] as String, style: TextStyle(color: Palette.faint))),
        if (published == null) ...[
          for (final p in v['problems'] as List)
            Padding(padding: const EdgeInsets.fromLTRB(16, 6, 16, 0), child: Text(p as String, style: TextStyle(fontSize: 13, color: Palette.danger))),
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 16, 16, 6),
            child: FilledButton(
              key: const ValueKey('maker publish'),
              onPressed: v['can_publish'] == true && busy == null ? _publish : null,
              child: Text(v['publish_label'] as String),
            ),
          ),
          Padding(padding: const EdgeInsets.symmetric(horizontal: 16), child: Text(v['rules'] as String, style: TextStyle(fontSize: 12, color: Palette.faint))),
        ] else ...[
          head(Pure.chat('stickers', 'link_heading')),
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 16),
            child: SelectableText(published['link'] as String, style: TextStyle(fontSize: 12.5, color: Palette.text)),
          ),
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 8, 16, 0),
            child: Align(
              alignment: Alignment.centerLeft,
              child: OutlinedButton.icon(
                key: const ValueKey('maker copy'),
                icon: const Icon(Icons.copy_rounded, size: 18),
                label: Text(l['copy_link'] as String),
                // Said where the system doesn't say it (copied.dart).
                onPressed: () => copyText(published['link'] as String, l['copied'] as String, (words) {
                  if (mounted) setState(() => said = (words, false));
                }, what: Copying.link),
              ),
            ),
          ),
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 8, 16, 0),
            child: Align(
              alignment: Alignment.centerLeft,
              child: OutlinedButton.icon(
                key: const ValueKey('maker view pack'),
                icon: const Icon(Icons.collections_rounded, size: 18),
                label: Text(l['view_pack'] as String),
                onPressed: () => host.openPack(context, published['pack'] as Json),
              ),
            ),
          ),
          if (servers.isNotEmpty) head(l['servers'] as String),
          for (final s in servers)
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 4, 16, 0),
              child: Align(
                alignment: Alignment.centerLeft,
                child: s['has_it'] == true
                    ? OutlinedButton(onPressed: null, child: Text(s['label'] as String))
                    : FilledButton(key: ValueKey('maker server ${s['id']}'), onPressed: () => _toServer(s), child: Text(s['label'] as String)),
              ),
            ),
        ],
      ]),
    );
  }
}

/// One sticker: its preview at Signal's size on light and on dark, its
/// emoji, its frame (a square chosen by pinch and drag), Remove
/// background, the outline and the space around, its place and the cover.
class _StickerEditScreen extends StatefulWidget {
  const _StickerEditScreen({required this.pack, required this.sticker});
  final _StickerPackScreenState pack;
  final String sticker;
  @override
  State<_StickerEditScreen> createState() => _StickerEditScreenState();
}

class _StickerEditScreenState extends State<_StickerEditScreen> {
  double? padding;
  String? busy;
  (String, bool)? said;

  _StickerPackScreenState get pack => widget.pack;
  MakerHost get host => pack.host;
  Json? get s => [for (final x in pack.view!['stickers'] as List) x as Json].where((x) => x['id'] == widget.sticker).firstOrNull;

  Future<void> _change(Json c) async {
    await pack.change(c);
    if (mounted) setState(() => said = pack.said);
  }

  Future<void> _emoji() async {
    final e = await host.pickEmoji(context);
    if (e != null) await _change({'change': 'toggle_emoji', 'sticker': widget.sticker, 'emoji': e});
  }

  Future<void> _square() async {
    final st = s;
    if (st == null) return;
    try {
      final picture = _bytes(await host.call('maker_picture', {'draft': pack.widget.draft, 'sticker': widget.sticker}));
      if (!mounted) return;
      final crop = await Navigator.of(context).push<Map<String, double>>(MaterialPageRoute(
        builder: (_) => PhotoCropScreen(preview: picture, width: st['width'] as int, height: st['height'] as int, round: false, title: Pure.chat('stickers', 'choose_square'), use: Pure.chat('stickers', 'use_square')),
      ));
      if (crop != null) await _change({'change': 'frame', 'sticker': widget.sticker, 'frame': {'kind': 'square', 'crop': crop}});
    } catch (e) {
      setState(() => said = (_said(e), true));
    }
  }

  Future<void> _frame(String kind) async {
    if (kind == 'square') return _square();
    await _change({'change': 'frame', 'sticker': widget.sticker, 'frame': {'kind': kind}});
  }

  /// Remove background, the model loaded the first time; or undo it.
  Future<void> _cutout(Json cut) async {
    if (cut['on'] == true || cut['kept'] == true) {
      return _change({'change': 'cutout', 'sticker': widget.sticker, 'on': cut['on'] != true});
    }
    final l = pack.labels;
    setState(() {
      busy = l['cutout_loading'] as String;
      said = null;
    });
    final model = await host.model(pack.widget.modelFile);
    if (model == null) {
      setState(() {
        busy = null;
        said = (l['cutout_missing'] as String, true);
      });
      return;
    }
    final ready = await host.call('maker_cutout_ready', {'model': model}) == true;
    if (mounted && ready) setState(() => busy = l['cutout_working'] as String);
    try {
      pack._show(await host.callApart('maker_cutout', {'draft': pack.widget.draft, 'sticker': widget.sticker, 'model': model}) as Json);
    } catch (e) {
      if (mounted) setState(() => said = (_said(e), true));
    }
    if (mounted) setState(() => busy = null);
  }

  @override
  Widget build(BuildContext context) {
    final st = s;
    final v = pack.view!;
    final l = pack.labels;
    if (st == null) return Scaffold(backgroundColor: Palette.chat, appBar: AppBar(backgroundColor: Palette.sidebar));
    final edit = st['edit'] as Json;
    final emoji = [for (final e in st['emoji'] as List) e as String];
    final cut = st['cutout'] as Json;
    final locked = v['locked'] == true;
    final pad = padding ?? (edit['padding'] as num).toDouble();
    Widget head(String t) => Padding(
          padding: const EdgeInsets.fromLTRB(16, 18, 16, 6),
          child: Text(Pure.capitals(t), style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted)),
        );
    Widget on(Color bg, String name) => Column(children: [
          Container(
            width: 176,
            height: 176,
            alignment: Alignment.center,
            decoration: BoxDecoration(color: bg, borderRadius: BorderRadius.circular(10)),
            child: SizedBox.square(dimension: 160, child: _CorePicture(host: host, draft: pack.widget.draft, sticker: widget.sticker, px: 320, edit: edit)),
          ),
          const SizedBox(height: 4),
          Text(name, style: TextStyle(fontSize: 12, color: Palette.muted)),
        ]);
    return Scaffold(
      backgroundColor: Palette.chat,
      appBar: AppBar(title: Text('${st['number']}'), backgroundColor: Palette.sidebar),
      bottomNavigationBar: _status(busy, said),
      body: ListView(padding: const EdgeInsets.only(bottom: 32), children: [
        const SizedBox(height: 12),
        Wrap(alignment: WrapAlignment.center, spacing: 12, runSpacing: 12, children: [
          on(Colors.white, l['light'] as String),
          on(const Color(0xFF313338), l['dark'] as String),
        ]),
        if (!locked) ...[
          head(l['emoji'] as String),
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 16),
            child: Wrap(spacing: 8, runSpacing: 8, crossAxisAlignment: WrapCrossAlignment.center, children: [
              for (final e in emoji)
                InputChip(
                  key: ValueKey('maker emoji $e'),
                  label: Text(e, style: const TextStyle(fontSize: 20)),
                  onDeleted: () => _change({'change': 'toggle_emoji', 'sticker': widget.sticker, 'emoji': e}),
                ),
              ActionChip(
                key: const ValueKey('maker add emoji'),
                avatar: const Icon(Icons.add_reaction_outlined, size: 18),
                label: Text(l['add_emoji'] as String),
                onPressed: emoji.length < (v['emoji_max'] as int) ? _emoji : null,
              ),
            ]),
          ),
          if (st['problem'] != null)
            Padding(padding: const EdgeInsets.fromLTRB(16, 6, 16, 0), child: Text(st['problem'] as String, style: TextStyle(fontSize: 13, color: Palette.danger))),
          head(l['frame'] as String),
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 16),
            child: Wrap(spacing: 8, runSpacing: 8, children: [
              for (final f in [for (final x in st['frames'] as List) x as Json])
                ChoiceChip(
                  key: ValueKey('maker frame ${f['kind']}'),
                  label: Text(f['label'] as String),
                  selected: f['selected'] == true,
                  onSelected: f['enabled'] == true ? (_) => _frame(f['kind'] as String) : null,
                ),
            ]),
          ),
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 16, 16, 0),
            child: Wrap(spacing: 12, runSpacing: 8, crossAxisAlignment: WrapCrossAlignment.center, children: [
              if (cut['on'] == true)
                OutlinedButton.icon(
                  key: const ValueKey('maker cutout'),
                  icon: const Icon(Icons.undo_rounded, size: 18),
                  label: Text(cut['label'] as String),
                  onPressed: busy == null ? () => _cutout(cut) : null,
                )
              else if (cut['can'] == true)
                FilledButton.icon(
                  key: const ValueKey('maker cutout'),
                  icon: const Icon(Icons.auto_fix_high_rounded, size: 18),
                  label: Text(cut['label'] as String),
                  onPressed: busy == null ? () => _cutout(cut) : null,
                ),
              if (cut['note'] != null) Text(cut['note'] as String, style: TextStyle(fontSize: 12.5, color: Palette.faint)),
            ]),
          ),
          SwitchListTile(
            key: const ValueKey('maker outline'),
            title: Text(st['outline_label'] as String),
            value: edit['outline'] == true,
            onChanged: (on) => _change({'change': 'outline', 'sticker': widget.sticker, 'on': on}),
          ),
          head(st['padding_label'] as String),
          Slider(
            key: const ValueKey('maker padding'),
            value: pad.clamp(0.0, 0.3),
            max: 0.3,
            divisions: 30,
            onChanged: (x) => setState(() => padding = x),
            onChangeEnd: (x) async {
              await _change({'change': 'padding', 'sticker': widget.sticker, 'padding': x});
              if (mounted) setState(() => padding = null);
            },
          ),
          Padding(
            padding: const EdgeInsets.fromLTRB(12, 8, 12, 0),
            child: Wrap(spacing: 4, runSpacing: 4, children: [
              TextButton.icon(
                icon: const Icon(Icons.arrow_back_rounded, size: 18),
                label: Text(l['earlier'] as String),
                onPressed: st['can_move_up'] == true ? () => _change({'change': 'move', 'sticker': widget.sticker, 'to': (st['number'] as int) - 2}) : null,
              ),
              TextButton.icon(
                icon: const Icon(Icons.arrow_forward_rounded, size: 18),
                label: Text(l['later'] as String),
                onPressed: st['can_move_down'] == true ? () => _change({'change': 'move', 'sticker': widget.sticker, 'to': st['number'] as int}) : null,
              ),
              TextButton.icon(
                key: const ValueKey('maker cover'),
                icon: Icon(st['cover'] == true ? Icons.star_rounded : Icons.star_border_rounded, size: 18),
                label: Text(st['cover'] == true ? l['cover'] as String : l['set_cover'] as String),
                onPressed: st['cover'] == true ? null : () => _change({'change': 'cover', 'sticker': widget.sticker}),
              ),
              TextButton.icon(
                key: const ValueKey('maker remove'),
                icon: Icon(Icons.delete_outline_rounded, size: 18, color: Palette.danger),
                label: Text(l['remove'] as String, style: TextStyle(color: Palette.danger)),
                onPressed: () async {
                  await _change({'change': 'remove', 'sticker': widget.sticker});
                  if (context.mounted) Navigator.pop(context);
                },
              ),
            ]),
          ),
        ],
      ]),
    );
  }
}
