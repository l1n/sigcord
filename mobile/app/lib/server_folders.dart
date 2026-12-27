// The rail's servers and folders (docs/design/server-folders.md), as on
// Discord: hold one to lift it, drop it beside another to move it there or
// on it to make a folder, or let go where it was for its menu, where all
// that dragging does can be done too. Core says what each drop would do
// (Pure.dropSide), does it (`arrange`), and has the menus' rows; `rail`
// comes back as it then is, on our other devices as well.

import 'package:flutter/gestures.dart' show kTouchSlop;
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/semantics.dart' show CustomSemanticsAction;

import 'emoji.dart';
import 'pure.dart';
import 'row_sheet.dart';
import 'screen_reader.dart' show Said;
import 'store.dart';
import 'theme.dart';

/// A server or a folder, as core names it: {server: id} or {folder: id}.
typedef RailRef = Map<String, dynamic>;

RailRef _refOf(Json item) => item['type'] == 'folder' ? {'folder': item['id']} : {'server': item['id']};

bool _same(RailRef a, RailRef b) => a['server'] == b['server'] && a['folder'] == b['folder'];

extension ServerFolders on GuildStore {
  /// Do [op]: what a drop comes to, or a menu row's `op`.
  Future<void> arrange(Json op) => run(() => guild.call('arrange', {'op': op}));

  Future<void> openFolder(String id, bool open) => run(() => guild.call('open_folder', {'id': id, 'open': open}));

  Future<void> markFolderRead(String id) => run(() => guild.call('mark_folder_read', {'id': id}));
}

/// Everything below Home on the rail. [tile] draws a server's icon, with
/// its unread mark and badge.
class RailItems extends StatefulWidget {
  const RailItems({super.key, required this.store, required this.tile, required this.onServerMenu});
  final GuildStore store;
  final Widget Function(Json server) tile;

  /// A server held and let go, or its menu asked for some other way.
  final void Function(Json server) onServerMenu;

  @override
  State<RailItems> createState() => _RailItemsState();
}

class _RailItemsState extends State<RailItems> {
  GuildStore get store => widget.store;

  /// Scrolls the rail while something's held at its top or bottom.
  EdgeDraggingAutoScroller? _scroller;

  @override
  void dispose() {
    _scroller?.stopAutoScroll();
    super.dispose();
  }

  void _scrollAt(Offset p) {
    final rail = Scrollable.maybeOf(context);
    if (rail == null) return;
    if (_scroller?.scrollable != rail) _scroller = EdgeDraggingAutoScroller(rail, velocityScalar: 20);
    _scroller!.startAutoScrollIfNecessary(Rect.fromCenter(center: p, width: 48, height: 96));
  }

  @override
  Widget build(BuildContext context) {
    final servers = {for (final s in store.servers) s['id'] as String: s};
    return Column(mainAxisSize: MainAxisSize.min, children: [
      for (final item in store.rail)
        if (item['type'] == 'folder') ..._folder(item, servers) else if (servers[item['id']] case final s?) _server(s),
    ]);
  }

  Widget _server(Json s) => _RailSpot(
        key: ValueKey('rail-${s['id']}'),
        store: store,
        item: {'server': s['id']},
        onMenu: () => widget.onServerMenu(s),
        onDrag: _scrollAt,
        onDragEnd: () => _scroller?.stopAutoScroll(),
        child: widget.tile(s),
      );

  List<Widget> _folder(Json f, Map<String, Json> servers) {
    final color = Color(0xFF000000 | (f['color'] as int));
    final open = f['open'] == true;
    final inside = [for (final id in (f['servers'] as List).cast<String>()) if (servers[id] case final s?) s];
    final head = _RailSpot(
      key: ValueKey('rail-folder-${f['id']}'),
      store: store,
      item: {'folder': f['id']},
      onMenu: () => showFolderActions(context, store, f),
      onDrag: _scrollAt,
      onDragEnd: () => _scroller?.stopAutoScroll(),
      child: _FolderTile(store: store, folder: f, inside: inside, color: color, onTap: () => store.openFolder(f['id'] as String, !open)),
    );
    if (!open) return [head];
    // Open: its servers under it, all on a strip of its colour.
    return [
      Stack(children: [
        Positioned(
          left: 12,
          width: 48,
          top: 4,
          bottom: 4,
          child: DecoratedBox(decoration: BoxDecoration(color: color.withValues(alpha: 0.18), borderRadius: BorderRadius.circular(16))),
        ),
        Column(mainAxisSize: MainAxisSize.min, children: [head, for (final s in inside) _server(s)]),
      ]),
      _FolderEnd(key: ValueKey('rail-end-${f['id']}'), store: store, folder: {'folder': f['id']}),
    ];
  }
}

/// A folder's own tile: small icons of what's inside while it's closed, a
/// folder in its colour while it's open.
class _FolderTile extends StatelessWidget {
  const _FolderTile({required this.store, required this.folder, required this.inside, required this.color, required this.onTap});
  final GuildStore store;
  final Json folder;
  final List<Json> inside;
  final Color color;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final open = folder['open'] == true;
    final holdsOpen = !open && inside.any((s) => s['id'] == store.serverId);
    final badge = folder['badge'] as Map?;
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 4),
      child: Row(children: [
        AnimatedContainer(
          duration: const Duration(milliseconds: 150),
          width: 4,
          height: open ? 0 : (holdsOpen ? 40 : (folder['unread'] == true ? 8 : 0)),
          decoration: BoxDecoration(color: Palette.unread, borderRadius: const BorderRadius.horizontal(right: Radius.circular(4))),
        ),
        const SizedBox(width: 8),
        Stack(clipBehavior: Clip.none, children: [
          InkWell(
            onTap: onTap,
            excludeFromSemantics: true,
            borderRadius: BorderRadius.circular(16),
            child: Container(
              width: 48,
              height: 48,
              padding: const EdgeInsets.all(5),
              alignment: Alignment.center,
              decoration: BoxDecoration(color: open ? null : color.withValues(alpha: 0.35), borderRadius: BorderRadius.circular(16)),
              child: open
                  ? Icon(Icons.folder_rounded, color: color, size: 26)
                  : Wrap(spacing: 2, runSpacing: 2, children: [
                      for (final s in inside.take(4)) _SmallIcon(store: store, server: s),
                    ]),
            ),
          ),
          if (badge != null && !open)
            Positioned(
              right: -4,
              bottom: -4,
              child: ExcludeSemantics(
                child: Container(
                  padding: const EdgeInsets.symmetric(horizontal: 5, vertical: 1),
                  decoration: BoxDecoration(
                      color: Palette.dangerFill, borderRadius: BorderRadius.circular(10), border: Border.all(color: Palette.rail, width: 3)),
                  child: Text(badge['text'] as String, style: const TextStyle(fontSize: 11, fontWeight: FontWeight.w700, color: Colors.white)),
                ),
              ),
            ),
        ]),
      ]),
    );
  }
}

class _SmallIcon extends StatelessWidget {
  const _SmallIcon({required this.store, required this.server});
  final GuildStore store;
  final Json server;

  @override
  Widget build(BuildContext context) {
    final icon = server['icon_emoji'] as String?;
    return Container(
      width: 18,
      height: 18,
      alignment: Alignment.center,
      decoration: BoxDecoration(color: Palette.sidebar, shape: BoxShape.circle),
      // Its size is the tile's, whatever the system's text size.
      child: MediaQuery.withNoTextScaling(
        child: icon != null
            ? EmojiText(icon, store: store, maxLines: 1, emojiSize: 12)
            : Text(initialOf(server['name'] as String), maxLines: 1, style: TextStyle(fontSize: 8, color: Palette.header, fontWeight: FontWeight.w600)),
      ),
    );
  }
}

/// One place on the rail: held, it lifts; let go where it was, it's its
/// menu; and what's dropped on it goes where core says.
class _RailSpot extends StatefulWidget {
  const _RailSpot({super.key, required this.store, required this.item, required this.child, required this.onMenu, required this.onDrag, required this.onDragEnd});
  final GuildStore store;
  final RailRef item;
  final Widget child;
  final VoidCallback onMenu;
  final void Function(Offset pointer) onDrag;
  final VoidCallback onDragEnd;

  @override
  State<_RailSpot> createState() => _RailSpotState();
}

class _RailSpotState extends State<_RailSpot> {
  /// What letting go here would do: "before", "after", "on".
  String? _side;

  /// Held and not moved: the menu's, not a drag.
  double _moved = 0;

  String? _sideAt(DragTargetDetails<RailRef> d) {
    final box = context.findRenderObject() as RenderBox;
    return Pure.dropSide(widget.store.rail, d.data, widget.item, box.globalToLocal(d.offset).dy / box.size.height);
  }

  void _show(String? side) {
    if (side != _side) setState(() => _side = side);
  }

  @override
  Widget build(BuildContext context) {
    final folder = widget.item['folder'] != null ? widget.store.rail.where((r) => _same(_refOf(r), widget.item)).firstOrNull : null;
    return DragTarget<RailRef>(
      onWillAcceptWithDetails: (d) => !_same(d.data, widget.item),
      onMove: (d) => _show(_sideAt(d)),
      onLeave: (_) => _show(null),
      onAcceptWithDetails: (d) {
        final side = _sideAt(d);
        _show(null);
        if (side != null) widget.store.arrange({'op': 'drop', 'item': d.data, 'side': side, 'target': widget.item});
      },
      builder: (context, _, __) => Stack(children: [
        // A screen reader's long press, which the drag's isn't.
        Semantics(
          container: folder != null,
          onLongPress: folder == null ? null : widget.onMenu,
          // A server's own says its menu itself (home.dart).
          // All it says, and not the small icons' initials as well.
          excludeSemantics: folder != null,
          label: folder?['spoken'] as String?,
          button: folder != null ? true : null,
          onLongPressHint: folder == null ? null : Pure.spoken('menu_hint'),
          customSemanticsActions: folder == null ? null : {CustomSemanticsAction(label: Pure.spoken('menu')): widget.onMenu},
          onTap: folder == null ? null : () => widget.store.openFolder(folder['id'] as String, folder['open'] != true),
          child: LongPressDraggable<RailRef>(
            data: widget.item,
            dragAnchorStrategy: pointerDragAnchorStrategy,
            feedback: Transform.translate(
              offset: const Offset(-36, -28),
              child: Opacity(opacity: 0.85, child: Material(type: MaterialType.transparency, child: SizedBox(width: 72, child: widget.child))),
            ),
            childWhenDragging: Opacity(opacity: 0.35, child: widget.child),
            onDragStarted: () => _moved = 0,
            onDragUpdate: (d) {
              _moved += d.delta.distance;
              if (_moved > kTouchSlop) widget.onDrag(d.globalPosition);
            },
            onDragEnd: (_) {
              widget.onDragEnd();
              if (_moved <= kTouchSlop) widget.onMenu();
            },
            child: widget.child,
          ),
        ),
        if (_side == 'before' || _side == 'after')
          Positioned(
            key: ValueKey('drop-$_side'),
            left: 12,
            width: 48,
            top: _side == 'before' ? 0 : null,
            bottom: _side == 'after' ? 0 : null,
            height: 4,
            child: DecoratedBox(decoration: BoxDecoration(color: Palette.green, borderRadius: BorderRadius.circular(2))),
          ),
        if (_side == 'on')
          Positioned(
            key: const ValueKey('drop-on'),
            left: 10,
            width: 52,
            top: 2,
            bottom: 2,
            child: IgnorePointer(
              child: DecoratedBox(decoration: BoxDecoration(border: Border.all(color: Palette.green, width: 3), borderRadius: BorderRadius.circular(18))),
            ),
          ),
      ]),
    );
  }
}

/// Under an open folder: what's dropped here goes after it, where beside its
/// last server it would go in.
class _FolderEnd extends StatefulWidget {
  const _FolderEnd({super.key, required this.store, required this.folder});
  final GuildStore store;
  final RailRef folder;

  @override
  State<_FolderEnd> createState() => _FolderEndState();
}

class _FolderEndState extends State<_FolderEnd> {
  bool _over = false;

  void _show(bool over) {
    if (over != _over) setState(() => _over = over);
  }

  @override
  Widget build(BuildContext context) => DragTarget<RailRef>(
        // Over 1: past the folder's tile and all under it.
        onWillAcceptWithDetails: (d) => Pure.dropSide(widget.store.rail, d.data, widget.folder, 2) == 'after',
        onMove: (_) => _show(true),
        onLeave: (_) => _show(false),
        onAcceptWithDetails: (d) {
          _show(false);
          widget.store.arrange({'op': 'drop', 'item': d.data, 'side': 'after', 'target': widget.folder});
        },
        builder: (context, _, __) => SizedBox(
          width: double.infinity,
          height: 16,
          child: !_over
              ? null
              : Align(
                  alignment: Alignment.centerLeft,
                  child: Container(
                    key: const ValueKey('drop-after'),
                    margin: const EdgeInsets.only(left: 12),
                    width: 48,
                    height: 4,
                    decoration: BoxDecoration(color: Palette.green, borderRadius: BorderRadius.circular(2)),
                  ),
                ),
        ),
      );
}

/// A folder's menu.
Future<void> showFolderActions(BuildContext context, GuildStore store, Json folder) => showRows<void>(context, (ctx) => [
      _heading(folder['title'] as String),
      ...arrangeTiles(context, ctx, store, {'folder': folder['id']}),
    ]);

/// The rows that arrange [item], for its menu ([sheet], which each closes).
List<Widget> arrangeTiles(BuildContext context, BuildContext sheet, GuildStore store, RailRef item) =>
    [for (final r in Pure.railMenu(store.rail, item)) _tile(context, sheet, store, item, r)];

Widget _tile(BuildContext context, BuildContext sheet, GuildStore store, RailRef item, Json r) {
  final kind = r['kind'] as String;
  final label = r['label'] as String;
  final color = r['danger'] == true ? Palette.danger : null;
  final op = r['op'] as Json?;
  return ListTile(
    key: ValueKey('arrange-${op?['op'] ?? kind}${op?['up'] ?? ''}'),
    leading: Icon(
        switch ((kind, op?['op'], op?['up'])) {
          ('mark_read', _, _) => Icons.mark_chat_read_outlined,
          ('settings', _, _) => Icons.settings_rounded,
          ('into', _, _) => Icons.create_new_folder_outlined,
          (_, 'new_folder', _) => Icons.create_new_folder_outlined,
          (_, 'put', _) => Icons.folder_outlined,
          (_, 'step', true) => Icons.arrow_upward_rounded,
          (_, 'step', _) => Icons.arrow_downward_rounded,
          _ => Icons.folder_off_outlined,
        },
        color: color),
    title: Text(label, style: color == null ? null : TextStyle(color: color)),
    trailing: kind == 'into' ? const Icon(Icons.chevron_right_rounded) : null,
    onTap: () {
      Navigator.pop(sheet);
      switch (kind) {
        case 'mark_read':
          store.markFolderRead(item['folder'] as String);
        case 'settings':
          showFolderSettings(context, store, item['folder'] as String);
        case 'into':
          showRows<void>(context, (ctx) => [
                _heading(label),
                for (final x in (r['rows'] as List).cast<Json>()) _tile(context, ctx, store, item, x),
              ]);
        default:
          if (op != null) store.arrange(op);
      }
    },
  );
}

/// Folder Settings: its name and colour.
Future<void> showFolderSettings(BuildContext context, GuildStore store, String id) async {
  final Json? s;
  try {
    s = await store.guild.call('folder_settings', {'id': id}) as Json?;
  } catch (e) {
    store.showNotice('$e');
    return;
  }
  if (s == null || !context.mounted) return;
  await showModalBottomSheet<void>(
    context: context,
    isScrollControlled: true,
    useSafeArea: true,
    builder: (ctx) => _FolderSettings(settings: s!, onSave: (name, color) => store.arrange({'op': 'style', 'folder': id, 'name': name, 'color': color})),
  );
}

class _FolderSettings extends StatefulWidget {
  const _FolderSettings({required this.settings, required this.onSave});
  final Json settings;
  final void Function(String name, int? color) onSave;

  @override
  State<_FolderSettings> createState() => _FolderSettingsState();
}

class _FolderSettingsState extends State<_FolderSettings> {
  Json get s => widget.settings;
  late final _name = TextEditingController(text: s['name'] as String);
  late final _colors = (s['colors'] as List).cast<int>();

  /// None given is the first.
  late int _color = s['color'] as int? ?? _colors.first;

  @override
  void dispose() {
    _name.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Padding(
        padding: EdgeInsets.fromLTRB(16, 16, 16, 16 + MediaQuery.viewInsetsOf(context).bottom),
        child: SingleChildScrollView(
          child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
            Text(s['title'] as String, style: _titleStyle),
            const SizedBox(height: 12),
            TextField(
              controller: _name,
              maxLength: s['max_name'] as int,
              decoration: InputDecoration(labelText: s['name_label'] as String, hintText: s['hint'] as String, floatingLabelBehavior: FloatingLabelBehavior.always),
              onSubmitted: (_) => _save(),
            ),
            const SizedBox(height: 8),
            Text(s['color_label'] as String, style: TextStyle(fontSize: 12, color: Palette.muted)),
            const SizedBox(height: 8),
            Wrap(spacing: 8, runSpacing: 8, children: [
              for (final c in _colors)
                Said(
                  Pure.spokenColor(c),
                  selected: c == _color,
                  onTap: () => setState(() => _color = c),
                  child: InkWell(
                    key: ValueKey('folder-color-$c'),
                    customBorder: const CircleBorder(),
                    onTap: () => setState(() => _color = c),
                    child: CircleAvatar(
                      radius: 18,
                      backgroundColor: Color(0xFF000000 | c),
                      child: c == _color ? const Icon(Icons.check, size: 18, color: Colors.white) : null,
                    ),
                  ),
                ),
            ]),
            const SizedBox(height: 16),
            FilledButton(key: const ValueKey('folder-save'), onPressed: _save, child: Text(s['save'] as String)),
          ]),
        ),
      );

  void _save() {
    Navigator.pop(context);
    widget.onSave(_name.text, _color == _colors.first ? null : _color);
  }
}

TextStyle get _titleStyle => TextStyle(fontSize: 18, fontWeight: FontWeight.w800, color: Palette.header);

Widget _heading(String t) => Padding(
      padding: const EdgeInsets.fromLTRB(16, 16, 16, 8),
      child: Text(t, maxLines: 1, overflow: TextOverflow.ellipsis, style: _titleStyle),
    );
