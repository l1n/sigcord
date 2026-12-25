// Explored: where we've been, uncovered on a map of its own like a scratch
// card, with the countries, regions and cities in it, a month to look back
// on and share as a picture, and totals compared with friends. The words
// and numbers are core's (friend_map/explored.rs); this draws them.

import 'dart:async';
import 'dart:io';
import 'dart:math' as math;
import 'dart:ui' as ui;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';

import 'attachments.dart' show NativeFiles;
import 'map_canvas.dart';
import 'map_draw.dart';
import 'map_extras.dart';
import 'map_host.dart';
import 'map_looks.dart';
import 'map_names.dart';
import 'map_slot_more.dart' show MapCredit;
import 'map_stage.dart';
import 'store.dart';
import 'theme.dart';

/// A veil over what we haven't seen, thin enough to make out the coast and
/// roads under it, lifted off the explored squares (zoom, squares: at up to
/// two zooms) with a glow along the edge.
class ScratchPainter extends CustomPainter {
  ScratchPainter({required this.camera, required this.layers, required this.veil, required this.glow, super.repaint});
  final Camera camera;
  final List<(int, List<(int, int)>)> layers;
  final Color veil, glow;

  @override
  void paint(Canvas canvas, Size size) {
    final all = Offset.zero & size;
    canvas.saveLayer(all, Paint());
    // Turned about the middle, as the map under it is.
    final flat = Camera(camera.lat, camera.lon, camera.zoom);
    final reach = all.inflate(camera.bearing == 0 ? 24 : size.longestSide);
    canvas.drawRect(all, Paint()..color = veil);
    canvas.translate(size.width / 2, size.height / 2);
    canvas.rotate(camera.turn);
    canvas.translate(-size.width / 2, -size.height / 2);
    final seen = Path(), halo = Path();
    for (final (z, cells) in layers) {
      final side = 256 * math.pow(2, camera.zoom - z).toDouble();
      // Far out a square is less than a dot: still a dot. Near, a hair
      // over its edge, so no line shows between two.
      final grow = math.max(0.5, (6 - side) / 2);
      for (final (x, y) in cells) {
        final (la, lo) = tileLatLon(x + 0.5, y + 0.5, z);
        final r = Rect.fromCenter(center: flat.toScreen(la, lo, size), width: side + 2 * grow, height: side + 2 * grow);
        if (!r.overlaps(reach)) continue;
        seen.addRect(r);
        halo.addRect(r.inflate(3));
      }
    }
    // The glow lies all over them, then goes with the veil: what's left of
    // it is the edge.
    canvas.drawPath(
        halo,
        Paint()
          ..color = glow
          ..maskFilter = const MaskFilter.blur(BlurStyle.normal, 7));
    canvas.drawPath(
        seen,
        Paint()
          ..blendMode = BlendMode.dstOut
          ..maskFilter = const MaskFilter.blur(BlurStyle.normal, 1.5));
    canvas.restore();
  }

  @override
  bool shouldRepaint(covariant ScratchPainter old) => true;
}

/// A month's squares as a shape: no map under it, no scale beside it.
class ShapePainter extends CustomPainter {
  ShapePainter(this.cells);
  final List<(int, int)> cells;

  /// The part of a month to draw: trips apart would be two specks, so the
  /// biggest patch alone, with what's within about 60 km of it.
  static List<(int, int)> patch(List<(int, int)> cells) {
    if (cells.isEmpty) return cells;
    final bins = <(int, int), int>{};
    for (final (x, y) in cells) {
      bins.update((x >> 5, y >> 5), (n) => n + 1, ifAbsent: () => 1);
    }
    final best = bins.entries.reduce((a, b) => b.value > a.value ? b : a).key;
    final cx = (best.$1 << 5) + 16, cy = (best.$2 << 5) + 16;
    return [
      for (final c in cells)
        if ((c.$1 - cx).abs() <= 60 && (c.$2 - cy).abs() <= 60) c,
    ];
  }

  @override
  void paint(Canvas canvas, Size size) {
    final part = patch(cells);
    if (part.isEmpty) return;
    var (x0, y0) = part.first;
    var (x1, y1) = part.first;
    for (final (x, y) in part) {
      x0 = math.min(x0, x);
      y0 = math.min(y0, y);
      x1 = math.max(x1, x);
      y1 = math.max(y1, y);
    }
    final side = math.min(math.min(size.width / (x1 - x0 + 1), size.height / (y1 - y0 + 1)), 44.0);
    final box = Rect.fromCenter(center: size.center(Offset.zero), width: side * (x1 - x0 + 1), height: side * (y1 - y0 + 1));
    final path = Path();
    for (final (x, y) in part) {
      path.addRRect(RRect.fromRectAndRadius(
          Rect.fromLTWH(box.left + (x - x0) * side, box.top + (y - y0) * side, side, side).deflate(side * 0.05), Radius.circular(side * 0.28)));
    }
    final light = RecapArt.light(box);
    canvas.drawPath(
        path,
        Paint()
          ..shader = light
          ..maskFilter = MaskFilter.blur(BlurStyle.normal, math.max(4, side * 0.5)));
    canvas.drawPath(path, Paint()..shader = light);
  }

  @override
  bool shouldRepaint(covariant ShapePainter old) => old.cells != cells;
}

/// The card's colours, and what's on it when our squares aren't: a quilt
/// made from the month's numbers alone, which are on the card anyway.
class RecapArt extends CustomPainter {
  RecapArt(this.seed);

  /// The month and its numbers, in words.
  final String seed;

  static const ground = [Color(0xFF2B1B4D), Color(0xFF14233F)];
  static const colors = [Color(0xFFFFC46B), Color(0xFFFF6F7D), Color(0xFFB07BFF), Color(0xFF4CC9F0)];
  static const paper = Color(0xFFFFF6EA), quiet = Color(0xFFC3B9DA);

  static Shader light(Rect r) => const LinearGradient(begin: Alignment.topLeft, end: Alignment.bottomRight, colors: colors).createShader(r);

  /// The same picture for the same numbers, on every phone.
  static int Function(int) dice(String seed) {
    var h = 0x811C9DC5;
    for (final c in seed.codeUnits) {
      h = ((h ^ c) * 0x01000193) & 0xFFFFFFFF;
    }
    return (n) {
      h = (h * 1103515245 + 12345) & 0x7FFFFFFF;
      return (h >> 12) % n;
    };
  }

  @override
  void paint(Canvas canvas, Size size) {
    const across = 8;
    final side = size.width / across, down = (size.height / side).round();
    final top = (size.height - down * side) / 2;
    final roll = dice(seed);
    final path = Path();
    void piece(double x, double y, int what, int turn) {
      final r = Rect.fromLTWH(x, y, side, side).deflate(side * 0.05);
      final corners = [r.topLeft, r.topRight, r.bottomRight, r.bottomLeft];
      switch (what) {
        case 0 || 1 || 2: // a quarter of a circle
          final c = corners[turn];
          path
            ..moveTo(c.dx, c.dy)
            ..arcTo(Rect.fromCircle(center: c, radius: r.width), turn * math.pi / 2, math.pi / 2, false)
            ..close();
        case 3:
          path.addOval(r.deflate(side * 0.12));
        case 4:
          path.addRRect(RRect.fromRectAndRadius(r, Radius.circular(side * 0.28)));
        case 5:
          path.addOval(r.deflate(side * 0.34));
      }
    }

    // The right half mirrors the left.
    for (var y = 0; y < down; y++) {
      for (var x = 0; x < across ~/ 2; x++) {
        final what = roll(7), turn = roll(4);
        piece(x * side, top + y * side, what, turn);
        piece((across - 1 - x) * side, top + y * side, what, const [1, 0, 3, 2][turn]);
      }
    }
    canvas.drawPath(path, Paint()..shader = light(Offset.zero & size));
  }

  @override
  bool shouldRepaint(covariant RecapArt old) => old.seed != seed;
}

class ExploredScreen extends StatefulWidget {
  const ExploredScreen({super.key, required this.source, this.open = ''});
  final MapSource source;

  /// A screenshot state: "map-recap" opens the newest month.
  final String open;

  @override
  State<ExploredScreen> createState() => _ExploredScreenState();
}

class _ExploredScreenState extends State<ExploredScreen> with TickerProviderStateMixin {
  MapSource get src => widget.source;
  Json? view;
  late final stage = MapStage(this)..addListener(_moved);
  late final tiles = MapTiles(src.tile);
  List<(int, List<(int, int)>)> layers = [];
  late final _looks = MapLooks.of(src)..addListener(_dressed);
  late final _names = MapNames(stage, (view) => src.call('map_names', view), this);
  Timer? _cells;

  /// Where we've been most, till the map has flown there from the world.
  List? _start;
  bool _opened = false;

  /// Once the map is laid out: what it's told before then is lost, as
  /// nothing moves it yet.
  void _begin() {
    final at = _start;
    if (at == null || !stage.ready || !mounted) return;
    _start = null;
    stage.go((at[0] as num).toDouble(), (at[1] as num).toDouble(), zoom: (at[2] as num).toDouble());
  }

  @override
  void initState() {
    super.initState();
    tiles.addListener(_names.more);
    _reload().then((_) {
      final months = (view?['months'] as List?) ?? const [];
      if (widget.open == 'map-recap' && mounted && months.isNotEmpty) _recap(months.first as Json);
    });
  }

  void _dressed() {
    if (mounted) setState(() {});
  }

  @override
  void dispose() {
    _cells?.cancel();
    _looks.removeListener(_dressed);
    _names.dispose();
    stage.dispose();
    tiles.dispose();
    super.dispose();
  }

  Future<void> _reload() async {
    try {
      final v = await src.call('map_explored') as Json;
      if (!mounted) return;
      if (!_opened) _start = v['most'] as List?;
      _opened = true;
      setState(() => view = v);
      _begin();
    } catch (_) {}
  }

  /// The squares for what's shown, a moment after the last move.
  void _moved() {
    if (_cells?.isActive ?? false) return;
    _cells = Timer(const Duration(milliseconds: 90), _loadCells);
  }

  Future<void> _loadCells() async {
    if (stage.size.isEmpty || !mounted) return;
    final cam = stage.camera;
    final z = (cam.zoom + 4).round().clamp(4, 17);
    final (x0, y0, x1, y1) = cam.tileBox(z, stage.size);
    // Past the date line the box is inside out: take the whole way round.
    final (l, r) = x0 <= x1 ? (x0, x1) : (0, (1 << z) - 1);
    try {
      final c = await src.call('map_explored_cells', {'z': z, 'x0': l, 'y0': y0, 'x1': r, 'y1': y1}) as Json;
      List<(int, int)> pairs(String k) => [for (final p in (c[k] as List).cast<List>()) (p[0] as int, p[1] as int)];
      if (mounted) setState(() => layers = [(c['z'] as int, pairs('cells')), (15, pairs('coarse'))]);
    } catch (_) {}
  }

  Widget _map() => LayoutBuilder(builder: (ctx, box) {
        final first = !stage.ready;
        stage.layout(box.biggest, EdgeInsets.zero, still: MediaQuery.disableAnimationsOf(ctx));
        if (first) {
          _moved();
          WidgetsBinding.instance.addPostFrameCallback((_) => _begin());
        }
        final look = _looks.now;
        return Stack(children: [
          Positioned.fill(
            child: MapTouch(
              stage: stage,
              onTap: () {},
              onLongPress: (_) {},
              onTouch: () {},
              child: Stack(fit: StackFit.expand, children: [
                MapCanvas(stage: stage, tiles: tiles, ground: MapGround(look: look, fogColor: Palette.rail, routeColor: Palette.accent)),
                IgnorePointer(
                  child: ListenableBuilder(
                    listenable: stage,
                    builder: (_, __) => CustomPaint(painter: ScratchPainter(camera: stage.camera, layers: layers, veil: Palette.rail.withAlpha(0x9E), glow: Palette.accent.withAlpha(0xD8))),
                  ),
                ),
                MapNamesView(names: _names, look: look),
              ]),
            ),
          ),
          Positioned(
            right: 12,
            bottom: 12,
            child: MapButton(icon: const Icon(Icons.public), tip: view?['world'] as String? ?? '', onTap: () => stage.go(20, stage.camera.lon, zoom: 2)),
          ),
          const Positioned(left: 8, bottom: 6, child: MapCredit('© OpenStreetMap', 'https://www.openstreetmap.org/copyright')),
        ]);
      });

  Future<void> _recap(Json month) async {
    final r = await src.call('map_recap', {'month': month['id']}).catchError((_) => null) as Json?;
    if (r == null || !mounted) return;
    await Navigator.of(context).push(MaterialPageRoute<void>(builder: (_) => RecapScreen(recap: r)));
  }

  Future<void> _forget(Json v) async {
    final yes = await showDialog<bool>(
      context: context,
      builder: (ctx) => AlertDialog(
        title: Text(v['forget'] as String),
        content: Text(v['forget_ask'] as String),
        actions: [
          TextButton(onPressed: () => Navigator.pop(ctx, false), child: const Text('Cancel')),
          TextButton(onPressed: () => Navigator.pop(ctx, true), child: Text('Forget', style: TextStyle(color: Palette.danger))),
        ],
      ),
    );
    if (yes != true) return;
    await src.call('map_clear_footprint').catchError((_) => null);
    await _reload();
    _moved();
  }

  Widget _places(String title, List names) => names.isEmpty
      ? const SizedBox.shrink()
      : ExpansionTile(
          shape: const Border(),
          title: Text('$title (${names.length})', style: TextStyle(color: Palette.header, fontWeight: FontWeight.w600)),
          children: [
            for (final n in names.cast<Json>())
              ListTile(
                dense: true,
                leading: Text(n['icon'] as String, style: const TextStyle(fontSize: 22)),
                title: Text(n['name'] as String, style: TextStyle(color: Palette.text)),
                subtitle: (n['line'] as String).isEmpty ? null : Text(n['line'] as String, style: TextStyle(color: Palette.muted)),
              ),
          ],
        );

  @override
  Widget build(BuildContext context) {
    final v = view;
    if (v == null) return Scaffold(appBar: AppBar(), body: const Center(child: CircularProgressIndicator()));
    final credit = (v['credit'] as List).cast<String>();
    return Scaffold(
      appBar: AppBar(title: Text(v['title'] as String)),
      body: Column(children: [
        // Out of the list, so a finger on it moves the map alone.
        // Large text needs more of the screen below it.
        SizedBox(height: MediaQuery.sizeOf(context).height * (MediaQuery.textScalerOf(context).scale(10) > 14 ? 0.4 : 0.55), child: ClipRect(child: _map())),
        Expanded(child: _list(v, credit)),
      ]),
    );
  }

  Widget _list(Json v, List<String> credit) => ListView(children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(16, 12, 16, 4),
          child: Text((v['empty'] ?? v['intro']) as String, style: TextStyle(color: Palette.muted)),
        ),
        if (v['empty'] == null) ...[
          StatRow((v['stats'] as List).cast<Json>()),
          if (v['around'] != null)
            Padding(padding: const EdgeInsets.fromLTRB(16, 0, 16, 8), child: Text(v['around'] as String, style: TextStyle(color: Palette.text))),
          if ((v['months'] as List).isNotEmpty) ...[
            MapHeading(v['recap'] as String),
            SizedBox(
              height: 44,
              child: ListView(scrollDirection: Axis.horizontal, padding: const EdgeInsets.symmetric(horizontal: 12), children: [
                for (final m in (v['months'] as List).cast<Json>())
                  Padding(
                    padding: const EdgeInsets.symmetric(horizontal: 4),
                    child: ActionChip(label: Text(m['name'] as String), onPressed: () => _recap(m)),
                  ),
              ]),
            ),
          ],
          _places('Countries', v['countries'] as List),
          _places('Regions', v['regions'] as List),
          _places('Cities', v['cities'] as List),
        ],
        CompareList(source: src, view: v['compare'] as Json, changed: _reload),
        if (v['empty'] == null)
          ListTile(
            leading: Icon(Icons.delete_outline, color: Palette.danger),
            title: Text(v['forget'] as String, style: TextStyle(color: Palette.danger)),
            onTap: () => _forget(v),
          ),
        Padding(
          padding: const EdgeInsets.all(16),
          child: GestureDetector(
            onTap: () => NativeFiles.openUrl(credit[1]),
            child: Text(credit[0], style: TextStyle(color: Palette.faint, fontSize: 12)),
          ),
        ),
      ]);
}

/// Numbers side by side, each over what it counts.
class StatRow extends StatelessWidget {
  const StatRow(this.stats, {super.key, this.color, this.sub});
  final List<Json> stats;
  final Color? color, sub;

  @override
  Widget build(BuildContext context) => Padding(
        padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 10),
        child: Wrap(spacing: 24, runSpacing: 10, children: [
          for (final s in stats)
            Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
              Text(s['value'] as String, style: TextStyle(color: color ?? Palette.header, fontSize: 22, fontWeight: FontWeight.bold)),
              Text(s['label'] as String, style: TextStyle(color: sub ?? Palette.muted, fontSize: 12)),
            ]),
        ]),
      );
}

/// Friends to compare with, those who chose us too in order.
class CompareList extends StatelessWidget {
  const CompareList({super.key, required this.source, required this.view, required this.changed});
  final MapSource source;
  final Json view;
  final Future<void> Function() changed;

  @override
  Widget build(BuildContext context) {
    final rows = (view['rows'] as List).cast<Json>();
    return Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
      MapHeading(view['title'] as String),
      Padding(padding: const EdgeInsets.fromLTRB(16, 0, 16, 8), child: Text(view['intro'] as String, style: TextStyle(color: Palette.muted, fontSize: 13))),
      if (rows.length < 2)
        Padding(padding: const EdgeInsets.fromLTRB(16, 0, 16, 8), child: Text(view['nobody'] as String, style: TextStyle(color: Palette.faint))),
      if (rows.length > 1)
        for (final r in rows)
          ListTile(
            leading: Row(mainAxisSize: MainAxisSize.min, children: [
              SizedBox(width: 22, child: Text(r['rank'] == null ? '' : '${r['rank']}', style: TextStyle(color: Palette.header, fontWeight: FontWeight.bold))),
              MapFace(source: source, aci: (r['aci'] ?? view['me']) as String?, name: r['name'] as String),
            ]),
            title: Text(r['name'] as String, style: TextStyle(color: Palette.text)),
            subtitle: (r['line'] as String).isEmpty ? null : Text(r['line'] as String, style: TextStyle(color: Palette.muted)),
            trailing: r['aci'] == null
                ? null
                : Switch(
                    value: r['on'] == true,
                    onChanged: (on) async {
                      await source.call('map_compare', {'aci': r['aci'], 'on': on}).catchError((_) => null);
                      await changed();
                    }),
          ),
    ]);
  }
}

/// Comparing with one friend, on their page.
class FriendCompare extends StatefulWidget {
  const FriendCompare({super.key, required this.source, required this.aci});
  final MapSource source;
  final String aci;
  @override
  State<FriendCompare> createState() => _FriendCompareState();
}

class _FriendCompareState extends State<FriendCompare> {
  Json? row;
  String title = '';

  @override
  void initState() {
    super.initState();
    _reload();
  }

  Future<void> _reload() async {
    try {
      final c = (await widget.source.call('map_explored') as Json)['compare'] as Json;
      final r = (c['rows'] as List).cast<Json>().where((r) => r['aci'] == widget.aci).firstOrNull;
      if (mounted) {
        setState(() {
          title = c['one'] as String;
          row = r;
        });
      }
    } catch (_) {}
  }

  @override
  Widget build(BuildContext context) {
    final r = row;
    if (r == null) return const SizedBox.shrink();
    return SwitchListTile(
      contentPadding: EdgeInsets.zero,
      secondary: Icon(Icons.explore_outlined, color: Palette.muted),
      title: Text(title, style: TextStyle(color: Palette.text)),
      subtitle: (r['line'] as String).isEmpty ? null : Text(r['line'] as String, style: TextStyle(color: Palette.muted, fontSize: 12)),
      value: r['on'] == true,
      onChanged: (on) async {
        await widget.source.call('map_compare', {'aci': widget.aci, 'on': on}).catchError((_) => null);
        await _reload();
      },
    );
  }
}

// ------------------------------------------------------------------- recap

/// A month as a card to share. What's on the card is all that's shared.
class RecapScreen extends StatefulWidget {
  const RecapScreen({super.key, required this.recap, this.share});
  final Json recap;

  /// The share sheet; tests pass their own.
  final Future<void> Function(String path)? share;

  @override
  State<RecapScreen> createState() => _RecapScreenState();
}

class _RecapScreenState extends State<RecapScreen> {
  final _card = GlobalKey();
  bool names = true;
  // Off: a shape can say more than its owner noticed.
  bool squares = false;
  bool busy = false;

  Future<void> _share() async {
    setState(() => busy = true);
    try {
      final box = _card.currentContext!.findRenderObject()! as RenderRepaintBoundary;
      final image = await box.toImage(pixelRatio: 3);
      final png = await image.toByteData(format: ui.ImageByteFormat.png);
      image.dispose();
      final path = '${await NativeFiles.tempDir()}/sigcord-${widget.recap['id']}.png';
      await File(path).writeAsBytes(png!.buffer.asUint8List());
      await (widget.share ?? (p) => NativeFiles.share(p, 'image/png'))(path);
    } catch (e) {
      if (mounted) ScaffoldMessenger.of(context).showSnackBar(const SnackBar(content: Text("Couldn't share the picture")));
    }
    if (mounted) setState(() => busy = false);
  }

  @override
  Widget build(BuildContext context) {
    final r = widget.recap;
    final w = r['words'] as Json;
    final cells = [for (final c in (r['cells'] as List).cast<List>()) (c[0] as int, c[1] as int)];
    final stats = (r['stats'] as List).cast<Json>();
    final seed = [r['title'], for (final s in stats) '${s['value']} ${s['label']}'].join(' ');
    return Scaffold(
      appBar: AppBar(title: Text(r['title'] as String)),
      body: ListView(padding: const EdgeInsets.all(20), children: [
        Center(
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 420),
            child: RepaintBoundary(
              key: _card,
              child: Container(
                decoration: const BoxDecoration(gradient: LinearGradient(begin: Alignment.topLeft, end: Alignment.bottomRight, colors: RecapArt.ground)),
                padding: const EdgeInsets.all(24),
                child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
                  AspectRatio(aspectRatio: 1, child: CustomPaint(painter: squares && cells.isNotEmpty ? ShapePainter(cells) : RecapArt(seed))),
                  const SizedBox(height: 20),
                  Text(r['title'] as String, style: const TextStyle(color: RecapArt.paper, fontSize: 30, fontWeight: FontWeight.w800, height: 1.1)),
                  const SizedBox(height: 14),
                  // Each as wide as its words, so none crowds the next.
                  Wrap(spacing: 24, runSpacing: 12, children: [
                    for (final s in stats)
                      Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                        Text(s['value'] as String, style: const TextStyle(color: RecapArt.paper, fontSize: 24, fontWeight: FontWeight.w800)),
                        Text(s['label'] as String, style: const TextStyle(color: RecapArt.quiet, fontSize: 13)),
                      ]),
                  ]),
                  if (names && r['names'] != null)
                    Padding(
                      padding: const EdgeInsets.only(top: 14),
                      child: Text(r['names'] as String, style: const TextStyle(color: RecapArt.paper, fontSize: 15)),
                    ),
                  const SizedBox(height: 16),
                  const Text('sigcord', textAlign: TextAlign.end, style: TextStyle(color: RecapArt.quiet, fontSize: 13, fontWeight: FontWeight.w700)),
                ]),
              ),
            ),
          ),
        ),
        const SizedBox(height: 12),
        if (r['names'] != null)
          SwitchListTile(contentPadding: EdgeInsets.zero, title: Text(w['names'] as String), value: names, onChanged: (v) => setState(() => names = v)),
        SwitchListTile(contentPadding: EdgeInsets.zero, title: Text(w['squares'] as String), value: squares, onChanged: (v) => setState(() => squares = v)),
        Text(w['note'] as String, style: TextStyle(color: Palette.muted, fontSize: 13)),
        const SizedBox(height: 16),
        FilledButton.icon(onPressed: busy ? null : _share, icon: const Icon(Icons.ios_share), label: Text(w['share'] as String)),
      ]),
    );
  }
}
