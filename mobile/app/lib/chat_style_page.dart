// "Chat color & wallpaper" (docs/design/chat-colours.md): for all chats, a
// server or one chat. What's on it, and every word, is core's (guild-ffi's
// chat_style.rs; guild_core::chat_style::page), the computer's too.

import 'dart:async';
import 'dart:math' as math;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'attachments.dart' show NativeFiles, PickedFile;
import 'chat_style.dart';
import 'mod_reason.dart' show confirmAsk;
import 'native.dart' show NativeError;
import 'pure.dart';
import 'screen_reader.dart';
import 'skin.dart';
import 'store.dart';
import 'theme.dart';

Color _rgb(Object? c) => Color(0xFF000000 | (c as int));

/// A menu's row to it, for [place]: "" (all chats, in Settings),
/// "server:" and its id, or "chat:" and its group. [sheet] closes first.
Widget chatStyleTile(BuildContext context, BuildContext sheet, GuildStore store, String place) => ListTile(
      key: const ValueKey('chat-style'),
      leading: const Icon(Icons.wallpaper_rounded),
      title: Text(Pure.chatStyleWords[place.isEmpty ? 'title' : 'menu'] as String),
      subtitle: place.isEmpty ? Text(Pure.chatStyleWords['note'] as String) : null,
      onTap: () {
        Navigator.pop(sheet);
        unawaited(showChatStyle(context, store, place));
      },
    );

Future<void> showChatStyle(BuildContext context, GuildStore store, String place) =>
    Navigator.of(context).push<void>(MaterialPageRoute(builder: (_) => ChatStylePage(store: store, place: place)));

class ChatStylePage extends StatefulWidget {
  const ChatStylePage({super.key, required this.store, required this.place, this.pick});
  final GuildStore store;
  final String place;

  /// Tests give the photo here.
  final Future<PickedFile?> Function()? pick;

  @override
  State<ChatStylePage> createState() => _ChatStylePageState();
}

class _ChatStylePageState extends State<ChatStylePage> {
  /// guild_core::chat_style::page::Page.
  Json? _page;
  Map<String, dynamic>? _theme;
  final _photo = WallpaperPhoto();
  late final StreamSubscription<Json> _changes;

  /// The custom colour that was held, for its three buttons; else they're
  /// the chosen one's.
  String? _about;
  bool _busy = false;

  /// Why a photo couldn't be used.
  String? _said;

  @override
  void initState() {
    super.initState();
    _changes = widget.store.guild.changes.listen((c) {
      if (c['type'] == 'chat_style') unawaited(_load());
    });
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    MediaQuery.highContrastOf(context);
    unawaited(_load());
  }

  @override
  void dispose() {
    unawaited(_changes.cancel());
    _photo.dispose();
    super.dispose();
  }

  Future<dynamic> _call(String method, Json params) => widget.store.guild.call(method, params);

  Future<void> _load() async {
    _theme = lookTheme();
    final Object? p;
    try {
      p = await _call('chat_style_page', {'place': widget.place, 'theme': _theme});
    } catch (_) {
      return; // The session is going.
    }
    if (!mounted || p is! Json) return;
    setState(() => _page = p as Json);
    if (await _photo.show(widget.store, (p['look'] as Json)['paper'] as Json?) && mounted) setState(() {});
  }

  /// A choice; its change (`chat_style`) draws the page again.
  Future<void> _set(String method, Json params) async {
    if (_said != null) setState(() => _said = null);
    try {
      await _call(method, {'place': widget.place, ...params});
    } catch (e) {
      if (mounted) setState(() => _said = e is NativeError ? e.text ?? e.message : '$e');
    }
  }

  Future<void> _pickPhoto() async {
    final screen = View.of(context).physicalSize;
    final PickedFile? f;
    try {
      f = await (widget.pick ?? () => NativeFiles.pick(images: true))();
    } catch (e) {
      if (mounted) setState(() => _said = '$e');
      return;
    }
    if (f == null || !mounted) return;
    setState(() => _busy = true);
    // Core makes a copy of its own; the picker's goes.
    await _set('set_wallpaper_photo', {'path': f.path, 'width': screen.width.round(), 'height': screen.height.round()});
    await NativeFiles.drop(f);
    if (mounted) setState(() => _busy = false);
  }

  Future<void> _edit(String? id) async {
    final draft = await _call('color_draft', {if (id != null) 'id': id}) as Json;
    if (!mounted) return;
    await Navigator.of(context).push<void>(MaterialPageRoute(builder: (_) => ColorEditorPage(store: widget.store, place: widget.place, draft: draft)));
  }

  Future<void> _delete(String id) async {
    final ask = await _call('delete_color_ask', {'id': id}) as Json?;
    if (!mounted || (ask != null && !await confirmAsk(context, widget.store, ask))) return;
    _about = null;
    await _set('delete_color', {'id': id});
  }

  @override
  Widget build(BuildContext context) {
    final p = _page;
    return Scaffold(
      appBar: AppBar(title: Text(Pure.chatStyleWords['title'] as String)),
      body: p == null
          ? const SizedBox.shrink()
          : SafeArea(
              child: LayoutBuilder(builder: (context, room) {
                // The preview stays in view: over the choices, or beside them
                // on a phone on its side, where there's no height for both.
                final beside = room.maxWidth > room.maxHeight && room.maxWidth >= 560;
                final preview = _Preview(page: p, photo: _photo);
                final whom = Text(p['whom'] as String, style: TextStyle(color: Palette.muted));
                if (beside) {
                  return Row(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
                    Padding(
                        padding: const EdgeInsets.fromLTRB(16, 4, 0, 16),
                        child: SizedBox(width: math.min(300, room.maxWidth * 0.42), child: preview)),
                    Expanded(child: _choices(p, whom)),
                  ]);
                }
                return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
                  Padding(
                      padding: const EdgeInsets.fromLTRB(16, 4, 16, 0),
                      child: SizedBox(height: (room.maxHeight * 0.4).clamp(130.0, 320.0), child: preview)),
                  Expanded(child: _choices(p, whom)),
                ]);
              }),
            ),
    );
  }

  Widget _choices(Json p, Widget whom) => ListView(
        key: const ValueKey('choices'),
        padding: const EdgeInsets.fromLTRB(16, 14, 16, 24),
        children: [
          whom,
          _heading(p['wallpaper'] as Json),
          _papers(p),
          for (final s in (p['switches'] as List).cast<Json>())
            SwitchListTile(
              key: ValueKey('wallpaper-${s['id']}'),
              contentPadding: EdgeInsets.zero,
              title: Text(s['label'] as String),
              subtitle: s['note'] == null ? null : Text(s['note'] as String, style: TextStyle(fontSize: 13, color: Palette.muted)),
              value: s['on'] == true,
              onChanged: (on) => _set('set_wallpaper_switch', {'which': s['id'], 'on': on}),
            ),
          const SizedBox(height: 14),
          Divider(height: 1, color: Palette.divider),
          _heading(p['color'] as Json),
          _colors(p),
          const SizedBox(height: 8),
          for (final r in (p['resets'] as List).cast<Json>())
            Align(
              alignment: Alignment.centerLeft,
              child: TextButton(
                key: ValueKey('reset-${r['what']}'),
                onPressed: () async {
                  if (await confirmAsk(context, widget.store, r['confirm'] as Json)) await _set('reset_chat_style', {'what': r['what']});
                },
                child: Text(r['label'] as String),
              ),
            ),
          const SizedBox(height: 12),
          Text(p['note'] as String, style: TextStyle(fontSize: 13, color: Palette.muted, height: 1.35)),
        ],
      );

  Widget _heading(Json section) => Padding(
        padding: const EdgeInsets.fromLTRB(0, 18, 0, 10),
        child: Wrap(spacing: 8, crossAxisAlignment: WrapCrossAlignment.center, children: [
          Semantics(
              header: true,
              child: Text(section['title'] as String, style: TextStyle(fontSize: 16, fontWeight: FontWeight.w700, color: Palette.header))),
          Text(section['value'] as String, style: TextStyle(fontSize: 14, color: Palette.muted)),
        ]),
      );

  Widget _colors(Json p) {
    final colors = (p['colors'] as List).cast<Json>();
    String? own(Json s) => (s['pick'] as Json)['kind'] == 'custom' ? (s['pick'] as Json)['id'] as String : null;
    final about = colors.where((s) => own(s) != null && (_about == null ? s['on'] == true : own(s) == _about)).firstOrNull;
    final [edit, duplicate, delete] = (p['custom_menu'] as List).cast<String>();
    final says = (about?['menu_says'] as List? ?? const ['', '', '']).cast<String>();
    return Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
      _Swatches(children: [
        for (final (i, s) in colors.indexed)
          _Swatch(
            key: ValueKey('color-$i'),
            label: s['spoken'] as String,
            name: s['name'] as String,
            on: s['on'] == true,
            circle: true,
            also: own(s) == null
                ? const {}
                : {
                    edit: () => _edit(own(s)),
                    if (p['add'] != null) duplicate: () => _set('duplicate_color', {'id': own(s)}),
                    delete: () => _delete(own(s)!),
                  },
            onTap: () {
              _about = null;
              _set('set_chat_color', {'color': s['pick']});
            },
            onHold: own(s) == null ? null : () => setState(() => _about = own(s)),
            child: Container(
              width: 40,
              height: 40,
              alignment: Alignment.center,
              decoration: s['ramp'] == null
                  ? BoxDecoration(shape: BoxShape.circle, color: Palette.accent)
                  : BoxDecoration(shape: BoxShape.circle, gradient: rampGradient(s['ramp'] as Json)),
              child: (s['pick'] as Json)['kind'] == 'auto'
                  ? const Text('A', textScaler: TextScaler.noScaling, style: TextStyle(color: Colors.white, fontSize: 14, fontWeight: FontWeight.w800))
                  : null,
            ),
          ),
        if (p['add'] != null)
          _Swatch(
            key: const ValueKey('color-new'),
            label: p['add'] as String,
            name: p['add'] as String,
            on: false,
            circle: true,
            onTap: () => _edit(null),
            child: Container(
              width: 40,
              height: 40,
              decoration: BoxDecoration(shape: BoxShape.circle, color: Palette.chip),
              child: Icon(Icons.add_rounded, color: Palette.header),
            ),
          ),
      ]),
      if (about != null)
        Padding(
          padding: const EdgeInsets.only(top: 6),
          child: Wrap(crossAxisAlignment: WrapCrossAlignment.center, children: [
            Text(about['name'] as String, style: TextStyle(color: Palette.text)),
            const SizedBox(width: 6),
            TextButton(key: const ValueKey('color-edit'), onPressed: () => _edit(own(about)), child: Text(edit, semanticsLabel: says[0])),
            TextButton(
              key: const ValueKey('color-duplicate'),
              onPressed: p['add'] == null ? null : () => _set('duplicate_color', {'id': own(about)}),
              child: Text(duplicate, semanticsLabel: says[1]),
            ),
            TextButton(
              key: const ValueKey('color-delete'),
              onPressed: () => _delete(own(about)!),
              child: Text(delete, semanticsLabel: says[2], style: TextStyle(color: Palette.danger)),
            ),
          ]),
        ),
    ]);
  }

  Widget _papers(Json p) {
    final photo = p['photo'] as Json;
    final chosen = photo['id'] != null;
    final look = p['look'] as Json;
    final frame = BoxDecoration(borderRadius: BorderRadius.circular(9), color: Palette.theme.chat);
    // The person's own is the first of them: a tap picks it, or another one.
    final own = chosen && look['skin'] != null
        ? Stack(fit: StackFit.expand, children: [
            Wallpaper(paper: look['paper'] as Json?, photo: _photo.image),
            _Mini(bar: Color((look['skin'] as Json)['bar'] as int), card: (look['skin'] as Json)['card'] as int?, ink: _rgb((look['inks'] as Json)['text'])),
          ])
        : ColoredBox(color: Palette.theme.chip, child: Icon(Icons.add_photo_alternate_outlined, color: Palette.theme.header, size: 26));
    return Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
      _Swatches(children: [
        _Swatch(
          key: const ValueKey('wallpaper-photo'),
          label: photo['spoken'] as String,
          name: photo['label'] as String,
          on: chosen,
          onTap: _busy ? null : _pickPhoto,
          child: Opacity(opacity: _busy ? 0.5 : 1, child: _Mini.frame(frame, own)),
        ),
        for (final (i, s) in (p['papers'] as List).cast<Json>().indexed)
          _Swatch(
            key: ValueKey('paper-$i'),
            label: s['spoken'] as String,
            name: s['name'] as String,
            on: s['on'] == true,
            onTap: () => _set('set_wallpaper', {'paper': s['pick']}),
            child: switch (s['mini']) {
              final Json m => _Mini.frame(frame.copyWith(gradient: rampGradient(m['ramp'] as Json)),
                  _Mini(bar: Color(m['bar'] as int), card: m['card'] as int?, ink: _rgb(m['ink']))),
              // None: the theme's own pane.
              _ => _Mini.frame(frame.copyWith(border: Border.all(color: Palette.theme.divider)),
                  _Mini(bar: Palette.theme.sidebar, card: null, ink: Palette.theme.text)),
            },
          ),
      ]),
      if (_said != null)
        Padding(padding: const EdgeInsets.only(top: 8), child: Semantics(liveRegion: true, child: Text(_said!, style: TextStyle(color: Palette.danger)))),
    ]);
  }
}

/// Swatches in columns as wide as their names need.
class _Swatches extends StatelessWidget {
  const _Swatches({required this.children});
  final List<Widget> children;

  @override
  Widget build(BuildContext context) => LayoutBuilder(builder: (context, room) {
        final scale = MediaQuery.textScalerOf(context).scale(10) / 10;
        final columns = math.max(2, room.maxWidth ~/ (74 * math.max(1, scale * 0.8)));
        final wide = room.maxWidth / columns;
        return Wrap(runSpacing: 10, children: [for (final c in children) SizedBox(width: wide - 0.01, child: c)]);
      });
}

/// A chat with a wallpaper, too small to read: its header, two messages (on
/// their cards, where they have them) and its composer.
class _Mini extends StatelessWidget {
  const _Mini({required this.bar, required this.card, required this.ink});
  final Color bar, ink;
  final int? card;

  static Widget frame(BoxDecoration d, Widget child) =>
      Container(width: 64, height: 88, clipBehavior: Clip.antiAlias, decoration: d, child: child);

  Widget _line(double wide, double alpha) =>
      Container(width: wide, height: 3, decoration: BoxDecoration(color: ink.withValues(alpha: alpha), borderRadius: BorderRadius.circular(2)));

  Widget _message(double a, double b) => Container(
        padding: const EdgeInsets.all(3),
        decoration: card == null ? null : BoxDecoration(color: Color(card!), borderRadius: BorderRadius.circular(5)),
        child: Row(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
          Container(width: 9, height: 9, decoration: BoxDecoration(color: ink.withValues(alpha: 0.55), shape: BoxShape.circle)),
          const SizedBox(width: 3),
          Column(crossAxisAlignment: CrossAxisAlignment.start, children: [const SizedBox(height: 1), _line(a, 0.9), const SizedBox(height: 2), _line(b, 0.6)]),
        ]),
      );

  @override
  Widget build(BuildContext context) => Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        Container(height: 13, color: bar, padding: const EdgeInsets.only(left: 6), alignment: Alignment.centerLeft, child: _line(20, 0.9)),
        Expanded(
          child: Padding(
            padding: const EdgeInsets.fromLTRB(4, 0, 4, 5),
            child: Column(mainAxisAlignment: MainAxisAlignment.end, crossAxisAlignment: CrossAxisAlignment.start, children: [
              _message(14, 28),
              SizedBox(height: card == null ? 2 : 4),
              _message(18, 23),
            ]),
          ),
        ),
        Container(
          height: 14,
          color: bar,
          padding: const EdgeInsets.all(3),
          child: DecoratedBox(decoration: BoxDecoration(color: ink.withValues(alpha: 0.18), borderRadius: BorderRadius.circular(6))),
        ),
      ]);
}

/// One to choose, over its name. The chosen one has a ring and a tick: not
/// by colour alone.
class _Swatch extends StatelessWidget {
  const _Swatch({super.key, required this.label, required this.name, required this.on, required this.onTap, required this.child, this.onHold, this.circle = false, this.also = const {}});
  final String label, name;
  final bool on, circle;
  final VoidCallback? onTap;
  final VoidCallback? onHold;

  /// What holding it offers, for a screen reader to do from here.
  final Map<String, VoidCallback> also;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final round = BorderRadius.circular(circle ? 24 : 13);
    return Said(
      label,
      selected: on,
      onTap: onTap,
      actions: also,
      child: InkWell(
        borderRadius: round,
        onTap: onTap,
        onLongPress: onHold,
        child: Column(mainAxisSize: MainAxisSize.min, children: [Stack(clipBehavior: Clip.none, children: [
          Container(
            padding: const EdgeInsets.all(2),
            decoration: BoxDecoration(borderRadius: round, border: Border.all(color: on ? Palette.accent : Colors.transparent, width: 2)),
            child: child,
          ),
          if (on)
            Positioned(
              right: -2,
              bottom: -2,
              child: Container(
                width: 20,
                height: 20,
                decoration: BoxDecoration(color: Palette.accent, shape: BoxShape.circle, border: Border.all(color: Palette.theme.chat, width: 2)),
                child: Icon(Icons.check_rounded, size: 12, color: Palette.onAccent),
              ),
            ),
        ]),
          const SizedBox(height: 3),
          Text(name,
              maxLines: 2,
              overflow: TextOverflow.ellipsis,
              textAlign: TextAlign.center,
              style: TextStyle(fontSize: 11.5, height: 1.2, fontWeight: on ? FontWeight.w600 : null, color: on ? Palette.header : Palette.muted)),
        ]),
      ),
    );
  }
}

/// A small chat as this one is with what's chosen: its header, two messages
/// and its composer.
class _Preview extends StatelessWidget {
  const _Preview({required this.page, required this.photo});
  final Json page;
  final WallpaperPhoto photo;

  @override
  Widget build(BuildContext context) {
    final look = page['look'] as Json;
    final (inks, mine) = (look['inks'] as Json?, look['mine'] as Json?);
    final p = inks == null ? Palette.theme : Palette.theme.onPaper(inks);
    final on = Surfaces.worn(look, Ground.over, Palette.theme);
    // The theme's own header is a line apart from the messages.
    final line = Border(bottom: BorderSide(color: on.bar == null ? p.rail : Colors.transparent));
    Widget message(Json m) => MergeSemantics(
          child: Container(
            padding: on.card == null ? const EdgeInsets.only(top: 10) : const EdgeInsets.fromLTRB(9, 8, 11, 8),
            margin: on.card == null ? null : const EdgeInsets.only(top: 7),
            decoration: on.card == null ? null : BoxDecoration(color: on.card, borderRadius: BorderRadius.circular(14)),
            child: Row(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
              CircleAvatar(radius: 16, backgroundColor: avatarColors[m['mine'] == true ? 1 : 0], child: const Icon(Icons.person_rounded, size: 19, color: Colors.white)),
              const SizedBox(width: 9),
              Flexible(
                child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                  Text.rich(TextSpan(children: [
                    TextSpan(
                        text: m['name'] as String,
                        style: TextStyle(
                            fontWeight: FontWeight.w700, fontSize: 14.5, color: m['mine'] == true && mine != null ? _rgb(mine['name']) : p.header)),
                    TextSpan(text: '  ${m['when']}', style: TextStyle(fontSize: 11, color: p.muted)),
                  ])),
                  Text(m['text'] as String, style: TextStyle(fontSize: 14.5, height: 1.3, color: p.text)),
                ]),
              ),
            ]),
          ),
        );
    // It's as high as there's room for: in very large text it shows less,
    // and larger.
    return MediaQuery.withClampedTextScaling(
      maxScaleFactor: 1.5,
      child: Container(
        key: const ValueKey('preview'),
        clipBehavior: Clip.antiAlias,
        decoration: BoxDecoration(borderRadius: BorderRadius.circular(16), color: p.chat),
        foregroundDecoration: BoxDecoration(borderRadius: BorderRadius.circular(16), border: Border.all(color: p.divider)),
        child: Stack(fit: StackFit.expand, children: [
          Wallpaper(paper: look['paper'] as Json?, photo: photo.image),
          Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
            Container(
              padding: const EdgeInsets.fromLTRB(14, 9, 14, 9),
              decoration: BoxDecoration(color: on.bar, border: line),
              // Only to be seen, as the composer is: neither does anything.
              child: Text(page['head'] as String,
                  semanticsLabel: '',
                  maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(fontSize: 15, fontWeight: FontWeight.w700, color: p.header)),
            ),
            Expanded(
              child: ClipRect(
                // The last message is what's left where there's room for one.
                child: OverflowBox(
                  alignment: Alignment.bottomLeft,
                  minHeight: 0,
                  maxHeight: double.infinity,
                  child: Padding(
                    padding: const EdgeInsets.fromLTRB(11, 0, 11, 9),
                    child: Column(
                        mainAxisSize: MainAxisSize.min,
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [for (final m in (page['preview'] as List).cast<Json>()) message(m)]),
                  ),
                ),
              ),
            ),
            Container(
              color: on.bar,
              padding: const EdgeInsets.fromLTRB(10, 6, 8, 7),
              child: Row(children: [
                Expanded(
                  child: Container(
                    padding: const EdgeInsets.symmetric(horizontal: 13, vertical: 7),
                    decoration: BoxDecoration(color: on.input, borderRadius: BorderRadius.circular(20)),
                    child: Text(page['hint'] as String,
                        semanticsLabel: '',
                        maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(fontSize: 13.5, color: p.muted)),
                  ),
                ),
                const SizedBox(width: 7),
                mine == null
                    ? SizedBox(width: 32, height: 32, child: Icon(Icons.send_rounded, color: p.accent))
                    : MineIcon(Icons.send_rounded, mine: mine),
              ]),
            ),
          ]),
        ]),
      ),
    );
  }
}

/// A colour of one's own (guild_core::chat_style::custom): one, or two and
/// a direction.
class ColorEditorPage extends StatefulWidget {
  const ColorEditorPage({super.key, required this.store, required this.place, required this.draft});
  final GuildStore store;
  final String place;
  final Json draft;

  @override
  State<ColorEditorPage> createState() => _ColorEditorPageState();
}

class _ColorEditorPageState extends State<ColorEditorPage> {
  late Json _draft = widget.draft;

  /// Which of a gradient's two the sliders are for.
  bool _second = false;

  String get _end => _second ? 'second' : 'first';

  void _tone(String k, double v) => setState(() => _draft = {
        ..._draft,
        _end: {...(_draft[_end] as Json), k: v.round()}
      });

  Future<void> _save() async {
    final store = widget.store;
    final ask = await store.guild.call('save_color_ask', {'draft': _draft}) as Json?;
    if (!mounted || (ask != null && !await confirmAsk(context, store, ask))) return;
    await store.guild.call('save_color', {'place': widget.place, 'draft': _draft});
    if (mounted) Navigator.pop(context);
  }

  @override
  Widget build(BuildContext context) {
    final e = Pure.colorEditor(_draft);
    final gradient = _draft['gradient'] == true;
    final tone = _draft[_end] as Json;
    final tracks = (e['tracks'] as List)[_second ? 1 : 0] as Json;
    final said = e['spoken'] as Json;
    Json slide(String k) => (said[k] as List)[_second ? 1 : 0] as Json;
    final (kinds, ends) = ((e['kinds'] as List).cast<String>(), (e['ends'] as List).cast<String>());
    Widget two(List<String> labels, bool second, ValueChanged<bool> pick) => Padding(
          padding: const EdgeInsets.only(top: 16),
          child: SegmentedButton<bool>(
            showSelectedIcon: false,
            // Beside each other, large words are cut in two.
            direction: MediaQuery.textScalerOf(context).scale(10) < 16 ? Axis.horizontal : Axis.vertical,
            style: SegmentedButton.styleFrom(shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(12))),
            segments: [for (final (i, l) in labels.indexed) ButtonSegment(value: i == 1, label: Text(l))],
            selected: {second},
            onSelectionChanged: (s) => pick(s.first),
          ),
        );
    return Scaffold(
      appBar: AppBar(title: Text(e['title'] as String), actions: [
        TextButton(key: const ValueKey('color-save'), onPressed: _save, child: Text(e['save'] as String)),
      ]),
      body: ListView(padding: const EdgeInsets.fromLTRB(16, 8, 16, 24), children: [
        Semantics(
          label: said['color'] as String,
          child: Container(height: 96, decoration: BoxDecoration(borderRadius: BorderRadius.circular(12), gradient: rampGradient(e['ramp'] as Json))),
        ),
        two(kinds, gradient, (on) => setState(() {
              _draft = {..._draft, 'gradient': on};
              _second = false;
            })),
        if (gradient) two(ends, _second, (on) => setState(() => _second = on)),
        _Track(name: 'hue', label: e['hue'] as String, said: slide('hue'), colors: (tracks['hues'] as List).cast<int>(), value: tone['hue'] as int, max: 359, onChanged: (v) => _tone('hue', v)),
        _Track(
            name: 'saturation',
            label: e['saturation'] as String,
            said: slide('saturation'),
            colors: (tracks['saturations'] as List).cast<int>(),
            value: tone['saturation'] as int,
            max: 100,
            onChanged: (v) => _tone('saturation', v)),
        if (gradient)
          _Track(
            name: 'direction',
            label: e['direction'] as String,
            said: said['direction'] as Json,
            value: _draft['degrees'] as int,
            max: 360 - (e['turn'] as int),
            step: e['turn'] as int,
            onChanged: (v) => setState(() => _draft = {..._draft, 'degrees': v.round()}),
          ),
      ]),
    );
  }
}

/// A slider under the colours it goes through.
class _Track extends StatelessWidget {
  const _Track({required this.name, required this.label, required this.said, required this.value, required this.max, required this.onChanged, this.colors = const [], this.step});
  /// Which of them, and what it's called.
  final String name, label;

  /// guild_core::chat_style::custom::Slide.
  final Json said;
  final List<int> colors;
  final int value, max;
  final int? step;
  final ValueChanged<double> onChanged;

  Json? _step(String way) => said[way] as Json?;

  /// To the step one way. (By one, as it slides, is for a finger.)
  VoidCallback? _go(String way) => _step(way) == null ? null : () => onChanged((_step(way)!['to'] as int).toDouble());

  @override
  Widget build(BuildContext context) => Padding(
        padding: const EdgeInsets.only(top: 20),
        child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
          ExcludeSemantics(child: Text(label, style: TextStyle(fontWeight: FontWeight.w600, color: Palette.header))),
          if (colors.isNotEmpty)
            Container(
              height: 12,
              // As far as the thumb goes.
              margin: const EdgeInsets.fromLTRB(24, 10, 24, 0),
              decoration: BoxDecoration(borderRadius: BorderRadius.circular(6), gradient: LinearGradient(colors: [for (final c in colors) _rgb(c)])),
            ),
          Semantics(
            slider: true,
            container: true,
            excludeSemantics: true,
            label: label,
            value: said['said'] as String,
            increasedValue: _step('up')?['said'] as String?,
            decreasedValue: _step('down')?['said'] as String?,
            onIncrease: _go('up'),
            onDecrease: _go('down'),
            child: Slider(
              key: ValueKey('slide-$name'),
              value: value.clamp(0, max).toDouble(),
              max: max.toDouble(),
              divisions: max ~/ (step ?? 1),
              onChanged: onChanged,
            ),
          ),
        ]),
      );
}
