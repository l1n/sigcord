// Settings, Data and storage (docs/design/storage-and-downloads.md): what
// downloads by itself on each connection, how big photos go, how long
// messages stay; and Manage storage, what takes the room, the chats and
// files that take the most, and looking at one and deleting it. What's on
// them, and every word, is core's (guild-ffi's data_settings.rs), the
// computer's too.

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'attachments.dart';
import 'chat_media.dart' show MediaSquare;
import 'downloads.dart';
import 'image_viewer.dart' show viewAttachment, viewable;
import 'inbox.dart' show openMention;
import 'mod_reason.dart' show confirmAsk;
import 'native.dart' show NativeError;
import 'pure.dart';
import 'row_sheet.dart';
import 'store.dart';
import 'text_spacing.dart';
import 'theme.dart';

Map<String, dynamic> get _words => (Pure.dataWords['storage'] as Map).cast<String, dynamic>();

String _saying(Object e) => e is NativeError ? e.text ?? e.message : '$e';

/// In the settings sheet.
class DataStorageTile extends StatelessWidget {
  const DataStorageTile({super.key, required this.onTap});
  final VoidCallback onTap;
  @override
  Widget build(BuildContext context) => ListTile(
        key: const ValueKey('data-storage'),
        leading: const Icon(Icons.sd_storage_outlined),
        title: Text(Pure.dataWords['title'] as String),
        subtitle: Text(_words['title'] as String),
        onTap: onTap,
      );
}

/// [onGoTo]: closes what the settings opened from, before a chat opens.
Future<void> showDataStorage(BuildContext context, GuildStore store, {VoidCallback? onGoTo}) =>
    Navigator.of(context).push<void>(MaterialPageRoute(builder: (_) => DataStorageScreen(store: store, onGoTo: onGoTo)));

class DataStorageScreen extends StatefulWidget {
  const DataStorageScreen({super.key, required this.store, this.onGoTo});
  final GuildStore store;
  final VoidCallback? onGoTo;
  @override
  State<DataStorageScreen> createState() => _DataStorageScreenState();
}

class _DataStorageScreenState extends State<DataStorageScreen> {
  /// guild_core::data_settings::Page.
  Json? _page;

  @override
  void initState() {
    super.initState();
    unawaited(_load());
  }

  Future<void> _load() async {
    final p = await widget.store.guild.call('data_settings').catchError((_) => null);
    if (!mounted || p is! Map) return;
    setState(() => _page = p.cast<String, dynamic>());
    PhotoQualityRow.read(p);
  }

  static List<Json> _choices(Json pick) => (pick['choices'] as List).cast<Json>();

  Future<void> _set(String method, Map<String, dynamic> params) async {
    try {
      await widget.store.guild.call(method, params);
    } catch (e) {
      widget.store.showNotice(_saying(e));
    }
    await _load();
  }

  /// One connection's kinds, ticked in place.
  Future<void> _kinds(int at) => showRows<void>(context, (_) => [
        StatefulBuilder(builder: (ctx, redraw) {
          final d = (_page!['downloads'] as List)[at] as Json;
          return Column(crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: [
            _SheetTitle(d['label'] as String),
            for (final k in (d['kinds'] as List).cast<Json>())
              CheckboxListTile(
                key: ValueKey('auto-${k['id']}'),
                title: Text(k['label'] as String),
                value: k['on'] == true,
                onChanged: (on) async {
                  await _set('set_auto_download', {'connection': d['connection'], 'kind': k['id'], 'on': on == true});
                  if (ctx.mounted) redraw(() {});
                },
              ),
          ]);
        }),
      ]);

  /// One of [pick]'s choices, by its place, or null.
  Future<int?> _one(Json pick) => showRows<int>(context, (ctx) {
        final choices = _choices(pick);
        return [
          _SheetTitle(pick['title'] as String),
          RadioGroup<int>(
            groupValue: choices.indexWhere((c) => c['on'] == true),
            onChanged: (v) => Navigator.pop(ctx, v),
            child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: [
              for (final (i, c) in choices.indexed)
                RadioListTile<int>(
                  key: ValueKey('choice-$i'),
                  value: i,
                  title: Text(c['label'] as String),
                  subtitle: c['note'] == null ? null : Text(c['note'] as String),
                ),
            ]),
          ),
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 4, 16, 16),
            child: Text(pick['note'] as String, style: TextStyle(fontSize: 12, color: Palette.muted)),
          ),
        ];
      });

  Future<void> _photos(Json pick) async {
    final i = await _one(pick);
    if (i != null) await _set('set_photo_quality', {'quality': _choices(pick)[i]['id']});
  }

  /// [key] is "keep" or "length". One that deletes is asked about first.
  Future<void> _limit(String key) async {
    final pick = _page![key] as Json;
    final i = await _one(pick);
    if (i == null || !mounted) return;
    Object? now(String k) => _choices(_page![k] as Json).firstWhere((c) => c['on'] == true)['id'];
    final limits = {'keep': now('keep'), 'length': now('length'), key: _choices(pick)[i]['id']};
    try {
      final ask = await widget.store.guild.call('chat_limits_ask', {'limits': limits}) as Map?;
      if (ask != null && (!mounted || !await confirmAsk(context, widget.store, ask.cast<String, dynamic>()))) return;
    } catch (e) {
      return widget.store.showNotice(_saying(e));
    }
    await _set('set_chat_limits', {'limits': limits});
  }

  @override
  Widget build(BuildContext context) {
    final p = _page;
    return Scaffold(
      appBar: AppBar(title: Text(Pure.dataWords['title'] as String)),
      body: p == null
          ? const Center(child: CircularProgressIndicator())
          : ListView(padding: EdgeInsets.only(bottom: MediaQuery.paddingOf(context).bottom + 16), children: [
              ListTile(
                key: const ValueKey('manage-storage'),
                leading: const Icon(Icons.folder_outlined),
                title: Text(p['storage'] as String),
                trailing: const Icon(Icons.chevron_right_rounded),
                onTap: () => Navigator.of(context)
                    .push<void>(MaterialPageRoute(builder: (_) => ManageStorageScreen(store: widget.store, onGoTo: widget.onGoTo))),
              ),
              _Heading(p['downloads_title'] as String),
              for (final (i, d) in (p['downloads'] as List).cast<Json>().indexed)
                ListTile(
                  key: ValueKey('downloads-${d['connection']}'),
                  title: Text(d['label'] as String),
                  subtitle: Text(d['value'] as String),
                  onTap: () => _kinds(i),
                ),
              _Note(p['downloads_note'] as String),
              // Not what the note is about: as far from it as a heading is.
              const SizedBox(height: 20),
              for (final s in (p['switches'] as List? ?? const []).cast<Json>())
                SwitchListTile(
                  key: ValueKey('switch-${s['id']}'),
                  title: Text(s['label'] as String),
                  subtitle: Text(s['note'] as String),
                  value: s['on'] == true,
                  onChanged: (on) => _set('set_data_switch', {'which': s['id'], 'on': on}),
                ),
              _Heading((p['photos'] as Json)['title'] as String),
              ListTile(
                key: const ValueKey('photos'),
                title: Text((p['photos'] as Json)['value'] as String),
                subtitle: Text((p['photos'] as Json)['note'] as String),
                onTap: () => _photos(p['photos'] as Json),
              ),
              _Heading(p['limits_title'] as String),
              for (final k in ['keep', 'length'])
                ListTile(
                  key: ValueKey(k),
                  title: Text((p[k] as Json)['title'] as String),
                  subtitle: Text((p[k] as Json)['value'] as String),
                  onTap: () => _limit(k),
                ),
            ]),
    );
  }
}

class _Heading extends StatelessWidget {
  const _Heading(this.text);
  final String text;
  @override
  Widget build(BuildContext context) => Padding(
        padding: const EdgeInsets.fromLTRB(16, 20, 16, 4),
        child: Text(text, style: TextStyle(fontSize: 13, fontWeight: FontWeight.w700, color: Palette.muted)),
      );
}

class _Note extends StatelessWidget {
  const _Note(this.text);
  final String text;
  @override
  Widget build(BuildContext context) =>
      Padding(padding: const EdgeInsets.fromLTRB(16, 4, 16, 0), child: Text(text, style: TextStyle(fontSize: 12, color: Palette.muted)));
}

class _SheetTitle extends StatelessWidget {
  const _SheetTitle(this.text);
  final String text;
  @override
  Widget build(BuildContext context) => Padding(
        padding: const EdgeInsets.fromLTRB(16, 18, 16, 6),
        child: Text(text, style: TextStyle(fontSize: 16, fontWeight: FontWeight.w800, color: Palette.header)),
      );
}

// ------------------------------------------------------------ the storage

/// What takes the room, by kind and by chat.
class ManageStorageScreen extends StatefulWidget {
  const ManageStorageScreen({super.key, required this.store, this.onGoTo});
  final GuildStore store;
  final VoidCallback? onGoTo;
  @override
  State<ManageStorageScreen> createState() => _ManageStorageScreenState();
}

class _ManageStorageScreenState extends State<ManageStorageScreen> {
  /// guild_core::storage_use::Use.
  Json? _use;
  String? _failed;

  @override
  void initState() {
    super.initState();
    unawaited(_read());
  }

  Future<void> _read() async {
    Json? use;
    String? failed;
    try {
      use = (await widget.store.guild.call('storage_use') as Map).cast<String, dynamic>();
    } catch (e) {
      failed = _saying(e);
    }
    if (!mounted) return;
    setState(() {
      _use = use ?? _use;
      _failed = failed;
    });
  }

  Future<void> _open(String title, Json which) async {
    await Navigator.of(context)
        .push<void>(MaterialPageRoute(builder: (_) => StorageFilesScreen(store: widget.store, title: title, which: which, onGoTo: widget.onGoTo)));
    if (mounted) await _read();
  }

  static Color _color(BuildContext context, Json kind) {
    final hex = kind[Theme.of(context).brightness == Brightness.dark ? 'color_dark' : 'color'] as String;
    return Color(0xFF000000 | int.parse(hex.substring(1), radix: 16));
  }

  @override
  Widget build(BuildContext context) {
    final u = _use;
    Widget says(String s) => Center(child: Padding(padding: const EdgeInsets.all(24), child: Text(s, textAlign: TextAlign.center, style: TextStyle(color: Palette.muted))));
    final Widget body;
    if (u == null) {
      body = says(_failed ?? _words['loading'] as String);
    } else if (u['bytes'] == 0) {
      body = says(_words['nothing'] as String);
    } else {
      final kinds = (u['kinds'] as List).cast<Json>(), chats = (u['chats'] as List).cast<Json>();
      const size = TextStyle(fontSize: 14, fontFeatures: [FontFeature.tabularFigures()]);
      const arrow = SizedBox(width: 24, child: Icon(Icons.chevron_right_rounded, size: 20));
      body = ListView(padding: EdgeInsets.only(bottom: MediaQuery.paddingOf(context).bottom + 16), children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(16, 16, 16, 12),
          child: Text(u['total'] as String, key: const ValueKey('storage-total'), style: TextStyle(fontSize: 28, fontWeight: FontWeight.w800, color: Palette.header)),
        ),
        Padding(
          padding: const EdgeInsets.fromLTRB(16, 0, 16, 8),
          child: ExcludeSemantics(
            child: ClipRRect(
              borderRadius: BorderRadius.circular(4),
              child: SizedBox(
                height: 12,
                child: Row(spacing: 2, children: [
                  // Parts too thin to see still show, so every kind has its colour.
                  for (final k in kinds)
                    Expanded(flex: ((k['share'] as num) * 1000).round().clamp(8, 1000), child: ColoredBox(color: _color(context, k), child: const SizedBox.expand())),
                ]),
              ),
            ),
          ),
        ),
        for (final k in kinds)
          ListTile(
            key: ValueKey('kind-${k['id']}'),
            minLeadingWidth: 12,
            leading: SizedBox.square(dimension: 12, child: DecoratedBox(decoration: BoxDecoration(color: _color(context, k), borderRadius: BorderRadius.circular(3)))),
            title: Text(k['label'] as String),
            trailing: Row(mainAxisSize: MainAxisSize.min, children: [Text(k['size'] as String, style: size), if (k['opens'] == true) arrow else const SizedBox(width: 24)]),
            onTap: k['opens'] == true ? () => _open(k['label'] as String, {'kind': k['id']}) : null,
          ),
        if (u['free'] case final String free) _Note(free),
        if (chats.isNotEmpty) _Heading(_words['chats'] as String),
        for (final c in chats)
          ListTile(
            key: ValueKey('chat-${c['group']}'),
            title: Text(c['title'] as String, maxLines: 1, overflow: TextOverflow.ellipsis),
            subtitle: Text(c['files'] as String),
            trailing: Row(mainAxisSize: MainAxisSize.min, children: [Text(c['size'] as String, style: size), arrow]),
            onTap: () => _open(c['title'] as String, {'group': c['group']}),
          ),
      ]);
    }
    return Scaffold(appBar: AppBar(title: Text(_words['title'] as String)), body: body);
  }
}

/// A kind's files, or a chat's ([which]), the biggest first.
class StorageFilesScreen extends StatefulWidget {
  const StorageFilesScreen({super.key, required this.store, required this.title, required this.which, this.onGoTo});
  final GuildStore store;
  final String title;
  final Json which;
  final VoidCallback? onGoTo;
  @override
  State<StorageFilesScreen> createState() => _StorageFilesScreenState();
}

class _StorageFilesScreenState extends State<StorageFilesScreen> {
  List<Json> _items = [];
  String _line = '';

  /// Where the next page starts; null at the end.
  int? _next = 0;
  bool _reading = false;

  @override
  void initState() {
    super.initState();
    unawaited(_more());
  }

  Future<void> _more() async {
    final from = _next;
    if (_reading || from == null) return;
    _reading = true;
    try {
      final p = (await widget.store.guild.call('storage_files', {'which': widget.which, 'from': from}) as Map).cast<String, dynamic>();
      if (!mounted) return;
      setState(() {
        _items = [..._items, ...(p['items'] as List).cast<Json>()];
        _line = p['line'] as String;
        _next = (p['next'] as num?)?.toInt();
      });
    } catch (e) {
      _next = null;
      widget.store.showNotice(_saying(e));
    } finally {
      _reading = false;
    }
  }

  /// [which] of them, once asked: "this device only", and what can't be had
  /// again. The list as it was, less those.
  Future<bool> _delete(Json which) async {
    try {
      final ask = await widget.store.guild.call('delete_files_ask', {'which': which}) as Map?;
      if (ask == null || !mounted || !await confirmAsk(context, widget.store, ask.cast<String, dynamic>())) return false;
      final ids = (await widget.store.guild.call('delete_files', {'which': which}) as List).cast<String>();
      await Downloads.of(widget.store).deleted(ids);
    } catch (e) {
      widget.store.showNotice(_saying(e));
      return false;
    }
    if (!mounted) return true;
    final shown = _items.length;
    _items = [];
    _next = 0;
    do {
      await _more();
    } while (mounted && _next != null && _items.length < shown);
    if (mounted && _items.isEmpty) Navigator.pop(context);
    return true;
  }

  static Json _file(Json r) => (r['attachment'] as Map).cast<String, dynamic>();
  static String _under(Json r) => Pure.chatMediaLine((r['size'] as num).toInt(), r['from'] as String, (r['sent_at'] as num).toInt());

  /// The file and what can be done with it.
  void _look(Json r) {
    final a = _file(r);
    ListTile row(BuildContext ctx, String key, IconData icon, String label, VoidCallback act, {Color? color}) => ListTile(
          key: ValueKey('storage-$key'),
          leading: Icon(icon, color: color),
          title: Text(label, style: TextStyle(color: color)),
          onTap: () {
            Navigator.pop(ctx);
            act();
          },
        );
    unawaited(showRows<void>(context, (ctx) => [
          if (viewable(a))
            SizedBox(
              height: 220,
              child: Padding(
                padding: const EdgeInsets.fromLTRB(16, 16, 16, 0),
                child: ClipRRect(
                  borderRadius: BorderRadius.circular(8),
                  child: MediaSquare(store: widget.store, a: a, label: _under(r), fit: BoxFit.contain, onTap: () => viewAttachment(context, widget.store, a, msg: _message(r))),
                ),
              ),
            ),
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 14, 16, 6),
            child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
              Text(r['name'] as String, maxLines: 2, overflow: TextOverflow.ellipsis, style: TextStyle(fontWeight: FontWeight.w700, color: Palette.header)),
              Text(_under(r), style: TextStyle(fontSize: 12, color: Palette.muted)),
            ]),
          ),
          row(ctx, 'open', Icons.open_in_full_rounded, _words['open'] as String, () => viewable(a) ? viewAttachment(context, widget.store, a, msg: _message(r)) : widget.store.openAttachment(a)),
          row(ctx, 'goto', Icons.chat_bubble_outline_rounded, Pure.chatMediaWords['go_to'] as String, () => _goTo(r)),
          row(ctx, 'delete', Icons.delete_outline_rounded, _words['delete'] as String, () => _delete({'ids': [a['id']]}), color: Palette.danger),
        ]));
  }

  /// Enough of its message for the viewer: this file alone, and whose.
  static Json _message(Json r) => {
        'group': r['group'],
        'author': r['author'],
        'sent_at': r['sent_at'],
        'attachments': [r['attachment']],
      };

  void _goTo(Json r) {
    final nav = Navigator.of(context);
    nav.popUntil((x) => x.isFirst);
    widget.onGoTo?.call();
    unawaited(openMention(nav, widget.store, {'message': r, 'server': r['server'], 'thread': r['thread']}));
  }

  @override
  Widget build(BuildContext context) => Scaffold(
        appBar: AppBar(
          title: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
            Text(widget.title, maxLines: 1, overflow: TextOverflow.ellipsis, style: textAt(context, 17).copyWith(fontWeight: FontWeight.w700)),
            if (_line.isNotEmpty) Text(_line, style: textAt(context, 12).copyWith(color: Palette.muted)),
          ]),
          actions: [
            if (_items.isNotEmpty)
              IconButton(
                key: const ValueKey('storage-delete-all'),
                tooltip: _words['delete_all'] as String,
                icon: Icon(Icons.delete_sweep_outlined, color: Palette.danger),
                onPressed: () => _delete(widget.which),
              ),
          ],
        ),
        body: ListView.builder(
          padding: EdgeInsets.only(bottom: MediaQuery.paddingOf(context).bottom + 12),
          itemCount: _items.length + 1,
          itemBuilder: (context, i) {
            if (i == _items.length) {
              // Drawn, there's room for more.
              if (_next != null && !_reading) scheduleMicrotask(_more);
              return Padding(
                padding: const EdgeInsets.fromLTRB(16, 12, 16, 12),
                child: Text(_words[_next != null ? 'loading' : _items.isEmpty ? 'no_files' : 'note'] as String,
                    textAlign: TextAlign.center, style: TextStyle(fontSize: 12, color: Palette.muted)),
              );
            }
            final r = _items[i], a = _file(r);
            return ListTile(
              key: ValueKey('file-${a['id']}'),
              leading: ClipRRect(
                borderRadius: BorderRadius.circular(6),
                child: SizedBox.square(
                  dimension: 48,
                  child: viewable(a)
                      ? ExcludeSemantics(child: MediaSquare(key: ValueKey('thumb-${a['id']}'), store: widget.store, a: a, label: ''))
                      : ColoredBox(color: Palette.sidebar, child: Icon(fileIcon(attachmentMime(a)), color: Palette.muted)),
                ),
              ),
              title: Text(r['name'] as String, maxLines: 1, overflow: TextOverflow.ellipsis),
              subtitle: Text(_under(r), maxLines: 2, overflow: TextOverflow.ellipsis, style: TextStyle(fontSize: 12, color: Palette.muted)),
              trailing: IconButton(
                tooltip: _words['delete'] as String,
                icon: Icon(Icons.delete_outline_rounded, color: Palette.danger),
                onPressed: () => _delete({'ids': [a['id']]}),
              ),
              onTap: () => _look(r),
            );
          },
        ),
      );
}
