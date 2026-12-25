// The friend map: friends who chose to share where they are, on an
// OpenFreeMap map drawn with a CustomPainter. Off until turned on, and
// nothing goes to anyone until they're picked one at a time. Core
// (guild_core::friend_map, through guild-ffi's map.rs) decides what goes
// to whom; this draws it and hands it the phone's location
// (Location.kt, Location.swift) when, and only as much as, it asks.

import 'dart:async';
import 'dart:math' as math;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter/services.dart';

import 'attachments.dart' show NativeFiles;
import 'debug_log.dart' show NativeLog;
import 'in_common.dart';
import 'location_disclosure.dart';
import 'map_draw.dart';
import 'map_native.dart';
import 'map_stickers.dart';
import 'notify.dart' show NativeNotify;
import 'people_picker.dart';
import 'pure.dart';
import 'store.dart';
import 'theme.dart';

/// What the map talks to: the native library in the app, a fake in tests.
abstract class MapSource {
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]);
  Future<Uint8List?> tile(int z, int x, int y);
  Stream<Json> get events;
  Future<Uint8List?> avatar(String aci);
  bool get demo;
}

class StoreMapSource implements MapSource {
  StoreMapSource(this.store);
  final GuildStore store;
  static final _tiles = <int, Future<NativeTiles>>{};

  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) => store.guild.call(method, params);
  @override
  Future<Uint8List?> tile(int z, int x, int y) async =>
      (await _tiles.putIfAbsent(store.guild.handle, () => NativeTiles.start(store.guild.handle))).tile(z, x, y);
  @override
  Stream<Json> get events => store.guild.changes.where((c) => c['type'] == 'map');
  @override
  Future<Uint8List?> avatar(String aci) => store.avatarOf(aci);
  @override
  bool get demo => store.demo;
}

// ------------------------------------------------------------- the phone

/// The phone's location, battery and vibration ("signal_guilds/location").
class Whereabouts {
  static const ch = MethodChannel('signal_guilds/location');

  static Future<T?> _call<T>(String method, [Object? args]) async {
    try {
      return await ch.invokeMethod<T>(method, args);
    } on MissingPluginException {
      return null; // tests
    }
  }

  /// {precise, coarse, background}: what's been allowed.
  static Future<Json> state() async => (await _call<Map>('state'))?.cast<String, dynamic>() ?? {};

  /// Ask for "foreground" (while using the app) or "background" (all the
  /// time): one step at a time, each after saying why.
  static Future<bool> ask(String which) async => await _call<bool>('ask', {'which': which}) ?? false;

  /// "off" | "foreground" | "background" | "live" (Capture, from core).
  static Future<void> capture(String mode) => _call('capture', {'mode': mode});
  static Future<void> vibrate() => _call('vibrate');

  /// Fixes from the platform, shaped as Fix in core.
  static void onFix(void Function(Json fix) f) {
    ch.setMethodCallHandler((call) async {
      if (call.method == 'fix' && call.arguments is Map) f((call.arguments as Map).cast<String, dynamic>());
    });
  }
}

/// Runs with the open account: a buzz, "You're with Ada" and arrivals as
/// notifications, and the phone's location as the map asks for it. The
/// demo's friends and whereabouts are made up, and it reads no location
/// until the person starts sharing or a trip there and allows it, through
/// the same questions a linked account gets (so it can be tried, and
/// reviewed for Google Play); then the phone's location goes to its
/// made-up friends, on this phone only.
class FriendMapHub {
  static StreamSubscription<Json>? _sub;
  static Timer? _poll;
  static bool mapOpen = false;
  // Unset: the first answer is always passed on (iOS may have kept
  // monitoring from before).
  static String _capturing = '';

  /// The demo may read the location (allowed in this demo, see above).
  static bool demoLocation = false;

  static void start(GuildStore store) {
    _sub?.cancel();
    _poll?.cancel();
    _capturing = '';
    demoLocation = false;
    final source = StoreMapSource(store);
    _sub = source.events.listen((e) {
      // Core's words for a moment worth one (none for the rest).
      final title = e['title'] as String?;
      if (title == null) return;
      if (e['event'] == 'buzz') Whereabouts.vibrate();
      NativeNotify.show(id: 0x6d6170 + (e['event'] as String).hashCode % 64, title: title, body: e['body'] as String? ?? '')
          .then((_) => NativeLog.log(3, 'map', "a moment's notification handed to the system (${e['event']})"),
              onError: (Object _) => NativeLog.log(3, 'map', "a moment's notification failed (${e['event']})"));
    });
    Whereabouts.onFix((fix) => source.call('map_fix', fix).catchError((_) => null));
    Future<void> tick() async {
      String want;
      try {
        want = await source.call('map_capture') as String;
      } catch (_) {
        return;
      }
      if (store.demo && !demoLocation) want = 'off';
      // Sharing with nobody: only while the map is on screen.
      if (want == 'foreground' && !mapOpen) want = 'off';
      if (want != _capturing) {
        _capturing = want;
        await Whereabouts.capture(want);
      }
    }

    _poll = Timer.periodic(const Duration(seconds: 3), (_) => tick());
  }
}

// ------------------------------------------------------------------ words
// The map's words are core's (Pure.mapDistance, mapEta, mapAgo, a
// friend's `facts`, a moment's title and body), as the desktop's.

/// Icons for core's names for a friend's card lines (friend_map::words::Fact).
const _factIcons = {
  'place': Icons.place_outlined,
  'approximate': Icons.blur_circular,
  'frozen': Icons.ac_unit,
  'ghost': Icons.visibility_off_outlined,
  'distance': Icons.straighten,
  'updated': Icons.schedule,
  'charging': Icons.battery_charging_full,
  'battery': Icons.battery_std,
  'speed': Icons.speed,
  'weather': Icons.thermostat,
  'trip': Icons.navigation_outlined,
  'together': Icons.people_outline,
};

/// A sharing mode's name ("Precise"), as Pure.mapShareEditor lists them.
String modeName(String? mode) =>
    ((Pure.mapShareEditor('off', null, located: true)['modes'] as List).cast<Json>().where((m) => m['mode'] == mode).firstOrNull?['label'] as String?) ?? '';

/// A pin's ring: grey when stale, green when live, else by mode (plain,
/// the theme's strongest text colour, when precise).
Color ringColor(Json f) {
  if (f['stale'] == true) return Palette.faint;
  if (f['live'] == true) return Palette.green;
  return switch (f['mode']) {
    'approximate' => Palette.warning,
    'frozen' => Palette.link,
    _ => Palette.header,
  };
}

Future<void> showFriendMap(BuildContext context, GuildStore store, {String open = '', Json? shareWith}) =>
    Navigator.of(context).push(MaterialPageRoute(
        builder: (ctx) => FriendMapScreen(
            source: StoreMapSource(store),
            open: open,
            shareWith: shareWith,
            // A server or group in common: leave the map for it.
            onOpen: (group, server) {
              Navigator.pop(ctx);
              openInCommon(store, group, server);
            })));

// ------------------------------------------------------------------ screen

class FriendMapScreen extends StatefulWidget {
  const FriendMapScreen({super.key, required this.source, this.open = '', this.shareWith, this.onOpen});
  final MapSource source;

  /// Opens a server or group in common from a friend's card.
  final OpenPlace? onOpen;

  /// Whose share settings to open (their menu's Share Location): `aci` and
  /// `name`. A map that's off asks to be turned on first; one another
  /// device sends for says so first.
  final Json? shareWith;

  /// A screenshot state: "friend-map-pin", "-share", "-places",
  /// "-footprint", "-onboarding", "-sticker", "-sticker-put".
  final String open;

  @override
  State<FriendMapScreen> createState() => _FriendMapScreenState();
}

class _FriendMapScreenState extends State<FriendMapScreen> with SingleTickerProviderStateMixin {
  MapSource get src => widget.source;
  Json? view;
  List<Json> people = [];
  /// Whose map it is, linked, as their licences ask: (words, URL).
  List<(String, String)> credits = [];
  /// Why the map isn't loading, in guild-map's words.
  String? trouble;
  Camera cam = Camera(37.8020, -122.4460, 15);
  bool centred = false;
  final tiles = <String, DrawList>{};
  final loading = <String>{};
  final failed = <String, DateTime>{};
  final photos = <String, Uint8List?>{};
  String? selected;
  (double, double)? picked;
  bool fog = false;
  List<(int, int)> fogCells = [];
  String? banner;
  Timer? _bannerTimer, _tick;
  StreamSubscription<Json>? _events;
  Size size = Size.zero;
  late final Ticker _ticker;
  Offset _velocity = Offset.zero;
  Duration _last = Duration.zero;
  double _scaleStart = 1, _zoomStart = 15;
  bool showOnboarding = false;
  /// The sticker whose card is open: (whose, id).
  (String?, int)? _sticker;
  /// One of ours being dragged, and where it's held.
  (int, double, double)? _held;
  /// [FriendMapScreen.shareWith], until their settings have opened.
  late Json? _shareWith = widget.shareWith;
  // Outlives rebuilds (the view refreshes every 2 s).
  final _placeName = TextEditingController();
  // The map's night colours, for dark themes (from map_look).
  Map<int, int> _night = {};

  @override
  void initState() {
    super.initState();
    FriendMapHub.mapOpen = true;
    _ticker = createTicker(_glide);
    _events = src.events.listen((e) {
      if (e['title'] != null) _say('${e['title']} · ${e['body']}');
      _reload();
    });
    _tick = Timer.periodic(const Duration(seconds: 2), (_) => _reload());
    showOnboarding = widget.open == 'friend-map-onboarding';
    src.call('map_look').then((r) {
      final pairs = ((r as Map)['night'] as List).cast<List>();
      if (mounted) setState(() => _night = {for (final p in pairs) p[0] as int: p[1] as int});
    }).catchError((_) {});
    _reload().then((_) {
      _openState();
      _openShare();
    });
  }

  @override
  void dispose() {
    FriendMapHub.mapOpen = false;
    if (selected != null) src.call('map_watch', {'aci': selected, 'on': false}).catchError((_) => null);
    _ticker.dispose();
    _events?.cancel();
    _tick?.cancel();
    _bannerTimer?.cancel();
    _placeName.dispose();
    super.dispose();
  }

  Future<void> _openState() async {
    final v = view;
    if (v == null || !mounted) return;
    final friends = (v['friends'] as List).cast<Json>();
    switch (widget.open) {
      case 'friend-map-pin':
        final ada = friends.where((f) => f['name'] == 'Ada').firstOrNull;
        if (ada != null) _select(ada);
      case 'friend-map-share':
        final grace = (await _pick('Grace')).firstOrNull;
        if (grace != null && mounted) _editShare(grace);
      case 'friend-map-sticker':
        final mine = _stickers.where((s) => s['movable'] == true).firstOrNull;
        if (mine != null) _openSticker(mine);
      case 'friend-map-sticker-put':
        _putSticker({'spot': [cam.lat, cam.lon]}, null);
      case 'friend-map-places':
        _placesSheet();
      case 'friend-map-footprint':
        setState(() => fog = true);
        _footprintSheet();
    }
  }

  /// Whom core offers to share with, for what's typed.
  Future<List<Json>> _pick(String query) async => ((await src.call('map_pick', {'query': query})) as List? ?? const []).cast<Json>();

  /// The settings asked for on opening, once the map is on and this phone
  /// is the one that shares.
  Future<void> _openShare() async {
    final who = _shareWith, v = view;
    if (who == null || !mounted || v == null || v['enabled'] != true) return;
    if (v['source'] != true) return _sharingSheet();
    _shareWith = null;
    var person = who;
    try {
      person = (await _pick('')).where((p) => p['aci'] == who['aci']).firstOrNull ?? who;
    } catch (_) {}
    if (mounted) _editShare(person);
  }

  /// "Share with someone…": the people picker, then the settings for one.
  Future<void> _shareWithSomeone() async {
    final w = _pickWords;
    final p = await pickPerson(
      context,
      title: w['open'] as String? ?? '',
      hint: w['search'] as String? ?? '',
      empty: w['empty'] as String? ?? '',
      find: _pick,
      face: (p) => _face(p['aci'] as String, p['name'] as String? ?? '', 36),
    );
    if (p != null && mounted) _editShare(p);
  }

  Json get _pickWords => (view?['pick_words'] as Map?)?.cast<String, dynamic>() ?? const {};

  Future<void> _reload() async {
    try {
      final r = await src.call('map_view') as Json;
      if (!mounted) return;
      setState(() {
        view = (r['view'] as Map).cast<String, dynamic>();
        people = ((r['people'] as List?) ?? []).cast<Json>();
        credits = [for (final c in ((r['credits'] as List?) ?? const []).cast<List>()) (c[0] as String, c[1] as String)];
        trouble = r['trouble'] as String?;
        if (!centred) {
          final me = view!['me'] as Json?;
          if (me != null) {
            cam = Camera((me['lat'] as num).toDouble(), (me['lon'] as num).toDouble(), 15);
          } else if (!src.demo) {
            cam = Camera(20, 0, 2);
          }
          centred = true;
        }
      });
      if (fog) _loadFog();
    } catch (_) {}
  }

  void _say(String text) {
    _bannerTimer?.cancel();
    setState(() => banner = text);
    _bannerTimer = Timer(const Duration(seconds: 6), () {
      if (mounted) setState(() => banner = null);
    });
  }

  /// Whether it worked; if not, it's said why.
  Future<bool> _run(String method, [Map<String, dynamic> params = const {}]) async {
    var ok = true;
    try {
      await src.call(method, params);
    } catch (e) {
      ok = false;
      if (mounted) _say('$e');
    }
    await _reload();
    return ok;
  }

  Future<void> _buzz(String aci) async {
    String said;
    try {
      said = await src.call('map_buzz', {'aci': aci}) as String? ?? '';
    } catch (e) {
      said = '$e';
    }
    if (mounted) _say(said);
    await _reload();
  }

  /// Buzz, beside someone we share with who has no card to have it on
  /// (core's `can_buzz`). It closes the sheet, which covers the answer.
  Widget? _buzzBeside(BuildContext sheet, Json? share) => share?['can_buzz'] != true
      ? null
      : TextButton(
          onPressed: () {
            Navigator.pop(sheet);
            _buzz(share!['aci'] as String);
          },
          child: const Text('Buzz'),
        );

  // ---------------------------------------------------------------- tiles

  DrawList? _ready(int z, int x, int y) => tiles['$z/$x/$y'];

  void _request(Placed p) {
    final key = p.key;
    if (tiles.containsKey(key) || loading.contains(key) || loading.length >= 6) return;
    final f = failed[key];
    // guild-map says when it's really asked for again.
    if (f != null && DateTime.now().difference(f) < const Duration(seconds: 5)) return;
    loading.add(key);
    src.tile(p.z, p.x, p.y).then((bytes) {
      loading.remove(key);
      if (!mounted) return;
      DrawList? d;
      try {
        d = bytes == null ? null : DrawList.decode(bytes);
      } on FormatException {
        d = null;
      }
      setState(() {
        if (d != null) {
          tiles[key] = d;
          if (tiles.length > 160) tiles.remove(tiles.keys.first);
        } else {
          failed[key] = DateTime.now();
        }
      });
    });
  }

  List<TileDraw> _sceneTiles() {
    final out = <TileDraw>[];
    for (final p in cam.tiles(size)) {
      final d = _ready(p.z, p.x, p.y);
      if (d != null) {
        out.add(TileDraw(p, d));
        continue;
      }
      _request(p);
      // An ancestor's part, until it comes; else children we have.
      TileDraw? stand;
      for (var k = 1; k <= math.min(4, p.z) && stand == null; k++) {
        final a = _ready(p.z - k, p.x >> k, p.y >> k);
        if (a == null) continue;
        final frac = 1 / (1 << k), mask = (1 << k) - 1;
        stand = TileDraw(p, a, ((p.x & mask) * frac, (p.y & mask) * frac, frac));
      }
      if (stand != null) {
        out.add(stand);
      } else if (p.z < maxDataZoom) {
        for (final (dx, dy) in const [(0, 0), (1, 0), (0, 1), (1, 1)]) {
          final c = _ready(p.z + 1, p.x * 2 + dx, p.y * 2 + dy);
          if (c == null) continue;
          final s = p.size / 2;
          out.add(TileDraw(Placed(p.z + 1, p.x * 2 + dx, p.y * 2 + dy, p.left + dx * s, p.top + dy * s, s), c));
        }
      }
    }
    return out;
  }

  Future<void> _loadFog() async {
    if (size.isEmpty) return;
    final (x0, y0, x1, y1) = cam.tileBox(15, size);
    if ((x1 - x0) * (y1 - y0) > 400000) return;
    try {
      final cells =
          (await src.call('map_footprint', {'x0': x0, 'y0': y0, 'x1': x1, 'y1': y1}) as List).map((c) => ((c as List)[0] as int, c[1] as int)).toList();
      if (mounted) setState(() => fogCells = cells);
    } catch (_) {}
  }

  // ---------------------------------------------------------------- gestures

  void _glide(Duration now) {
    final dt = (now - _last).inMicroseconds / 1e6;
    _last = now;
    if (dt <= 0) return;
    // Keeps 2% of its speed per second.
    final k = math.pow(0.02, dt).toDouble();
    final d = _velocity * ((k - 1) / math.log(0.02));
    _velocity *= k;
    setState(() => cam.pan(d));
    if (_velocity.distance < 20) _ticker.stop();
  }

  void _onScaleStart(ScaleStartDetails d) {
    _ticker.stop();
    _scaleStart = 1;
    _zoomStart = cam.zoom;
  }

  void _onScaleUpdate(ScaleUpdateDetails d) {
    setState(() {
      cam.pan(d.focalPointDelta);
      if (d.pointerCount > 1 && d.scale != _scaleStart) {
        final target = _zoomStart + math.log(d.scale) / math.ln2;
        cam.zoomAt(target - cam.zoom, d.localFocalPoint, size);
      }
    });
  }

  void _onScaleEnd(ScaleEndDetails d) {
    final v = d.velocity.pixelsPerSecond;
    if (d.pointerCount == 0 && v.distance > 50) {
      _velocity = v;
      _last = Duration.zero;
      _ticker.start();
    }
    if (fog) _loadFog();
  }

  void _zoomBy(double dz) => setState(() => cam.zoomAt(dz, size.center(Offset.zero), size));

  void _centre(double lat, double lon) => setState(() {
        cam
          ..lat = lat
          ..lon = lon
          ..zoom = math.max(cam.zoom, 14);
        _ticker.stop();
      });

  void _select(Json? f) {
    final aci = f?['aci'] as String?;
    if (aci == selected) return;
    final old = selected;
    // Looking at a friend's pin makes them live while we look.
    if (old != null) src.call('map_watch', {'aci': old, 'on': false}).catchError((_) => null);
    if (aci != null) src.call('map_watch', {'aci': aci, 'on': true}).catchError((_) => null);
    setState(() {
      selected = aci;
      picked = null;
      _sticker = null;
    });
    if (f != null && f['lat'] != null) _centre((f['lat'] as num).toDouble(), (f['lon'] as num).toDouble());
  }

  Uint8List? _photo(String aci) {
    if (photos.containsKey(aci)) return photos[aci];
    photos[aci] = null;
    src.avatar(aci).then((b) {
      if (b != null && mounted) setState(() => photos[aci] = b);
    }).catchError((_) {});
    return null;
  }

  Widget _face(String aci, String name, double size) {
    final p = _photo(aci);
    return CircleAvatar(
      radius: size / 2,
      backgroundColor: Palette.blurple,
      backgroundImage: p == null ? null : MemoryImage(p),
      child: p == null
          ? Text(name.isEmpty ? '?' : name.characters.first.toUpperCase(),
              style: TextStyle(color: Palette.onAccent, fontSize: size * 0.42, fontWeight: FontWeight.bold))
          : null,
    );
  }

  // ---------------------------------------------------------------- build

  @override
  Widget build(BuildContext context) {
    final v = view;
    if (v == null) return Scaffold(appBar: AppBar(title: const Text('Friend Map')), body: const Center(child: CircularProgressIndicator()));
    if (v['enabled'] != true || showOnboarding) {
      return Scaffold(appBar: AppBar(title: const Text('Friend Map')), body: _onboarding(v['enabled'] == true));
    }
    return Scaffold(
      appBar: AppBar(title: const Text('Friend Map'), actions: [
        IconButton(tooltip: 'Places', icon: const Icon(Icons.place_outlined), onPressed: _placesSheet),
        IconButton(tooltip: 'Footprint', icon: const Icon(Icons.directions_walk), onPressed: _footprintSheet),
      ]),
      body: Column(children: [
        Expanded(child: _map(v)),
        _bottomBar(v),
      ]),
    );
  }

  Widget _onboarding(bool enabled) {
    Widget point(IconData icon, String title, String body) => Padding(
          padding: const EdgeInsets.symmetric(vertical: 8),
          child: Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
            Icon(icon, color: Palette.green),
            const SizedBox(width: 12),
            Expanded(
              child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                Text(title, style: TextStyle(color: Palette.header, fontWeight: FontWeight.w600)),
                const SizedBox(height: 2),
                Text(body, style: TextStyle(color: Palette.muted, fontSize: 13)),
              ]),
            ),
          ]),
        );
    return ListView(padding: const EdgeInsets.all(20), children: [
      Text('See where your friends are', style: TextStyle(color: Palette.header, fontSize: 22, fontWeight: FontWeight.bold)),
      const SizedBox(height: 8),
      Text(
          'A map of the friends who choose to share with you, and you with them. It’s off until you turn it on, and even then nobody sees anything until you pick them, one at a time.',
          style: TextStyle(color: Palette.muted)),
      const SizedBox(height: 8),
      point(Icons.group_outlined, 'Only the friends you pick',
          'Share with each friend separately: precisely, roughly (a few kilometres), frozen in one place, or as a ghost who’s on the map but nowhere. For an hour, until tomorrow, or until you stop.'),
      point(Icons.lock_outline, 'End-to-end encrypted through Signal',
          'Locations travel inside Signal messages only your friend’s devices can open. Signal’s own apps receive them silently and show nothing; no other server is involved.'),
      point(Icons.place_outlined, 'What a friend sees',
          'Where you are (as you chose), how accurate, when, your battery, speed and heading; the weather and your place’s name only if you turn those on for them.'),
      point(Icons.phone_android, 'What stays on this phone',
          'Your places, the visits worked out from them, and your footprint (the streets you’ve explored) are never sent.'),
      point(Icons.public, 'Map tiles and weather',
          'Once it’s on, map tiles come from OpenFreeMap, which sees your IP address and the area you look at, as with any web map. Weather, if you share it, comes from Open-Meteo for a spot rounded to about 10 km.'),
      const SizedBox(height: 16),
      FilledButton(
        onPressed: () async {
          if (!enabled) await _run('map_enable', {'on': true});
          setState(() => showOnboarding = false);
          _openShare();
        },
        child: Text(enabled ? 'Continue' : 'Turn on the friend map'),
      ),
    ]);
  }

  Widget _map(Json v) {
    final friends = (v['friends'] as List).cast<Json>();
    final me = v['me'] as Json?;
    final trip = v['trip'] as Json?;
    return LayoutBuilder(builder: (context, box) {
      final s = Size(box.maxWidth, box.maxHeight);
      if (s != size) {
        size = s;
        if (fog) WidgetsBinding.instance.addPostFrameCallback((_) => _loadFog());
      }
      final circles = <(double, double, double, Color)>[];
      if (me != null) {
        circles.add(((me['lat'] as num).toDouble(), (me['lon'] as num).toDouble(), (me['acc'] as num).toDouble(), Palette.accent.withAlpha(0x26)));
      }
      for (final f in friends) {
        if (f['lat'] == null || (f['acc'] as num) <= 60) continue;
        circles.add((
          (f['lat'] as num).toDouble(),
          (f['lon'] as num).toDouble(),
          (f['acc'] as num).toDouble(),
          f['mode'] == 'approximate' ? Palette.warning.withAlpha(0x2E) : Palette.accent.withAlpha(0x1F)
        ));
      }
      final route = (me != null && trip != null && trip['lat'] != null)
          ? (((me['lat'] as num).toDouble(), (me['lon'] as num).toDouble()), ((trip['lat'] as num).toDouble(), (trip['lon'] as num).toDouble()))
          : null;
      final painter = MapPainter(
        camera: cam,
        tiles: _sceneTiles(),
        fog: fog ? fogCells : null,
        circles: circles,
        route: route,
        look: Palette.current.dark ? MapLook.night(_night) : const MapLook.day(),
        fogColor: Palette.rail.withAlpha(0xB3),
        routeColor: Palette.accent,
      );
      final pins = <Widget>[];
      if (me != null) {
        final p = cam.toScreen((me['lat'] as num).toDouble(), (me['lon'] as num).toDouble(), s);
        pins.add(Positioned(
          left: p.dx - 9,
          top: p.dy - 9,
          // Named for screen readers (and the on-device tests, which follow
          // it as the phone moves: scripts/device-itest.sh).
          child: Semantics(
            container: true,
            label: 'Your location',
            // Not for touching: a sticker under it still is.
            child: IgnorePointer(
              child: Container(
                  width: 18,
                  height: 18,
                  decoration: BoxDecoration(color: Palette.accent, shape: BoxShape.circle, border: Border.all(color: Palette.onAccent, width: 3))),
            ),
          ),
        ));
      }
      for (final f in friends) {
        if (f['lat'] == null) continue;
        final p = cam.toScreen((f['lat'] as num).toDouble(), (f['lon'] as num).toDouble(), s);
        if (p.dx < -40 || p.dy < -60 || p.dx > s.width + 40 || p.dy > s.height + 40) continue;
        pins.add(_pin(f, p));
      }
      return Stack(children: [
        Positioned.fill(
          child: GestureDetector(
            onScaleStart: _onScaleStart,
            onScaleUpdate: _onScaleUpdate,
            onScaleEnd: _onScaleEnd,
            onDoubleTapDown: (d) => setState(() => cam.zoomAt(1, d.localPosition, s)),
            onDoubleTap: () {},
            onTap: () => setState(() {
              _select(null);
              picked = null;
              _sticker = null;
            }),
            onLongPressStart: (d) => setState(() {
              _select(null);
              _sticker = null;
              picked = cam.fromScreen(d.localPosition, s);
            }),
            child: CustomPaint(painter: painter, size: s),
          ),
        ),
        for (final s in _stickers)
          if (_stickerOnMap(s, size) case final w?) w,
        ...pins,
        Positioned(
          top: 12,
          right: 12,
          child: Column(children: [
            _control(Icons.add, 'Zoom in', () => _zoomBy(1)),
            _control(Icons.remove, 'Zoom out', () => _zoomBy(-1)),
            if (me != null) _control(Icons.my_location, 'Where I am', () => _centre((me['lat'] as num).toDouble(), (me['lon'] as num).toDouble())),
            _control(Icons.directions_walk, 'Footprint', () {
              setState(() => fog = !fog);
              if (fog) _loadFog();
            }, on: fog),
          ]),
        ),
        if (banner != null)
          Positioned(
            top: 12,
            left: 60,
            right: 60,
            child: Center(
              child: Container(
                padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 8),
                decoration: BoxDecoration(color: Palette.menu.withAlpha(0xF2), borderRadius: BorderRadius.circular(18)),
                child: Text(banner!, style: TextStyle(color: Palette.header, fontSize: 13), textAlign: TextAlign.center),
              ),
            ),
          ),
        if (trouble != null)
          Positioned(
            left: 12,
            right: 12,
            bottom: 24,
            child: Center(
              child: Container(
                padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 6),
                decoration: BoxDecoration(color: Palette.menu.withAlpha(0xF2), borderRadius: BorderRadius.circular(8)),
                child: Text(trouble!, style: TextStyle(color: Palette.text, fontSize: 12), textAlign: TextAlign.center),
              ),
            ),
          ),
        if (selected != null) ...[_card(friends.where((f) => f['aci'] == selected).firstOrNull)],
        if (picked != null) _pickedCard(picked!),
        if (_opened case final s?)
          Positioned(
            left: 12,
            right: 12,
            bottom: 24,
            child: MapStickerCard(src: src, s: s, run: _run, onClose: () => setState(() => _sticker = null)),
          ),
        if (v['capture'] == 'live')
          // Above the attribution, which can be as wide as a phone.
          Positioned(
            left: 0,
            bottom: 18,
            child: Container(
              padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 2),
              color: Palette.green,
              // White on green, as on every fill.
              child: const Text('Live: sharing every few seconds', style: TextStyle(color: Colors.white, fontSize: 11)),
            ),
          ),
        Positioned(
          right: 0,
          bottom: 0,
          child: Container(
            padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 2),
            color: Palette.chat.withAlpha(0xCC),
            child: Wrap(spacing: 6, children: [for (final (text, url) in credits) _credit(text, url, 10)]),
          ),
        ),
      ]);
    });
  }

  Widget _credit(String text, String url, double size) => Semantics(
        link: true,
        child: GestureDetector(
          onTap: () => NativeFiles.openUrl(url),
          child: Text(text, style: TextStyle(color: Palette.muted, fontSize: size)),
        ),
      );

  Widget _control(IconData icon, String tip, VoidCallback onTap, {bool on = false}) => Padding(
        padding: const EdgeInsets.only(bottom: 6),
        child: Material(
          color: on ? Palette.accent : Palette.menu.withAlpha(0xEB),
          borderRadius: BorderRadius.circular(8),
          child: InkWell(
            borderRadius: BorderRadius.circular(8),
            onTap: onTap,
            child: Tooltip(message: tip, child: SizedBox(width: 40, height: 40, child: Icon(icon, color: on ? Palette.onAccent : Palette.header, size: 20))),
          ),
        ),
      );

  Widget _pin(Json f, Offset p) {
    final sel = f['aci'] == selected;
    final size = sel ? 44.0 : 36.0;
    final ring = ringColor(f);
    final battery = f['battery'] as int?;
    final charging = f['charging'] == true;
    final low = battery != null && battery <= 15 && !charging;
    return Positioned(
      left: p.dx - size / 2 - 3,
      top: p.dy - size - 12,
      child: GestureDetector(
        onTap: () => _select(f),
        child: Column(mainAxisSize: MainAxisSize.min, children: [
          Container(
            padding: const EdgeInsets.all(3),
            decoration: BoxDecoration(color: ring, shape: BoxShape.circle, border: f['together'] == true ? Border.all(color: Palette.green, width: 2) : null),
            child: _face(f['aci'] as String, f['name'] as String? ?? '', size),
          ),
          if (battery != null)
            Transform.translate(
              offset: const Offset(0, -6),
              child: Container(
                padding: const EdgeInsets.symmetric(horizontal: 4),
                decoration: BoxDecoration(color: low ? Palette.dangerFill : Palette.menu, borderRadius: BorderRadius.circular(6)),
                child: Row(mainAxisSize: MainAxisSize.min, children: [
                  if (charging) Icon(Icons.bolt, size: 10, color: Palette.warning),
                  Text('$battery%', style: TextStyle(color: low ? Colors.white : Palette.header, fontSize: 10)),
                ]),
              ),
            ),
          Container(width: 2, height: 6, color: ring),
        ]),
      ),
    );
  }

  // -------------------------------------------------------------- stickers

  List<Json> get _stickers => ((view?['stickers'] as List?) ?? const []).cast<Json>();
  Json get _stickerWords => (view?['sticker_words'] as Json?) ?? const {};
  Json? get _opened => _sticker == null ? null : _stickers.where((s) => (s['from'], s['id']) == _sticker).firstOrNull;

  void _openSticker(Json s) {
    _select(null);
    setState(() {
      picked = null;
      _sticker = (s['from'] as String?, s['id'] as int);
    });
  }

  void _putSticker(Json at, String? pin) =>
      showPutSticker(context, src: src, at: at, pin: pin, friends: ((view?['sticker_friends'] as List?) ?? const []).cast<Json>(), run: _run);

  /// A tap opens its card; a drag moves one of ours at a spot.
  Widget? _stickerOnMap(Json s, Size size) {
    final held = _held != null && s['from'] == null && _held!.$1 == s['id'] ? (_held!.$2, _held!.$3) : null;
    if (held == null && s['lat'] == null) return null;
    final (lat, lon) = held ?? ((s['lat'] as num).toDouble(), (s['lon'] as num).toDouble());
    final px = (s['px'] as num).toDouble(), half = px / 2;
    final at = cam.toScreen(lat, lon, size);
    final p = at + Offset((s['dx'] as num).toDouble(), (s['dy'] as num).toDouble());
    if (p.dx < -half || p.dy < -half || p.dx > size.width + half || p.dy > size.height + half) return null;
    final movable = s['movable'] == true;
    final id = s['id'] as int;
    return Positioned(
      key: ValueKey('map-sticker-${s['from'] ?? 'me'}-$id'),
      left: p.dx - half - 2,
      top: p.dy - half - 2,
      child: GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTap: () => _openSticker(s),
        onPanUpdate: !movable
            ? null
            : (d) => setState(() {
                  final from = _held?.$1 == id ? (_held!.$2, _held!.$3) : (lat, lon);
                  final (la, lo) = cam.fromScreen(cam.toScreen(from.$1, from.$2, size) + d.delta, size);
                  _held = (id, la, lo);
                }),
        onPanEnd: !movable
            ? null
            : (_) async {
                final h = _held;
                if (h == null) return;
                await _run('map_move_sticker', {'id': id, 'lat': h.$2, 'lon': h.$3});
                if (mounted && _held == h) setState(() => _held = null);
              },
        child: Container(
          decoration: BoxDecoration(
              borderRadius: BorderRadius.circular(10), border: Border.all(width: 2, color: (s['from'], id) == _sticker ? Palette.accent : Colors.transparent)),
          child: MapStickerFace(src: src, s: s, size: px),
        ),
      ),
    );
  }

  /// All of them, with those whose pin isn't on the map.
  void _stickersSheet() {
    showModalBottomSheet<void>(
      context: context,
      builder: (ctx) => SafeArea(
        child: ListView(shrinkWrap: true, padding: const EdgeInsets.all(16), children: [
          Text(_stickerWords['section'] as String? ?? '', style: TextStyle(color: Palette.header, fontSize: 16, fontWeight: FontWeight.bold)),
          for (final s in _stickers)
            ListTile(
              contentPadding: EdgeInsets.zero,
              leading: MapStickerFace(src: src, s: s, size: 32),
              title: Text(s['title'] as String, style: TextStyle(color: Palette.text)),
              subtitle: Text(s['detail'] as String, style: TextStyle(color: Palette.muted, fontSize: 12)),
              onTap: () {
                Navigator.pop(ctx);
                if (s['lat'] != null) _centre((s['lat'] as num).toDouble(), (s['lon'] as num).toDouble());
                _openSticker(s);
              },
            ),
        ]),
      ),
    );
  }

  Widget _card(Json? f) {
    if (f == null) return const SizedBox.shrink();
    // Core's lines for the card (as the desktop's); the icons are ours.
    final facts = [
      for (final x in ((f['facts'] as List?) ?? const []).cast<Json>()) (_factIcons[x['icon']] ?? Icons.info_outline, x['text'] as String, x['credit'] as List?),
    ];
    return Positioned(
      left: 12,
      right: 12,
      bottom: 24,
      child: Material(
        color: Palette.modal.withAlpha(0xF7),
        borderRadius: BorderRadius.circular(12),
        child: Padding(
          padding: const EdgeInsets.all(14),
          child: Column(crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: [
            Row(children: [
              Container(
                  padding: const EdgeInsets.all(2),
                  decoration: BoxDecoration(color: ringColor(f), shape: BoxShape.circle),
                  child: _face(f['aci'] as String, f['name'] as String? ?? '', 40)),
              const SizedBox(width: 10),
              Expanded(
                child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                  Text(f['name'] as String? ?? '', style: TextStyle(color: Palette.header, fontWeight: FontWeight.bold)),
                  Text('${modeName(f['mode'] as String?)} sharing', style: TextStyle(color: Palette.muted, fontSize: 12)),
                ]),
              ),
            ]),
            const SizedBox(height: 8),
            for (final (icon, text, credit) in facts)
              Padding(
                padding: const EdgeInsets.symmetric(vertical: 2),
                child: Row(children: [
                  Icon(icon, size: 16, color: Palette.muted),
                  const SizedBox(width: 8),
                  Expanded(
                    child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                      Text(text, style: TextStyle(color: Palette.text, fontSize: 13)),
                      if (credit != null) _credit(credit[0] as String, credit[1] as String, 11),
                    ]),
                  ),
                ]),
              ),
            InCommonView(
                key: ValueKey('in-common-${f['aci']}'),
                call: (m, p) => src.call(m, p),
                aci: f['aci'] as String,
                store: switch (src) { StoreMapSource s => s.store, _ => null },
                onOpen: (group, server) => widget.onOpen?.call(group, server)),
            const SizedBox(height: 8),
            Row(children: [
              FilledButton.icon(
                onPressed: () => _buzz(f['aci'] as String),
                icon: const Icon(Icons.vibration, size: 18),
                label: const Text('Buzz'),
              ),
              const SizedBox(width: 8),
              OutlinedButton.icon(
                onPressed: () => _tripSheet({'kind': 'friend', 'aci': f['aci']}, f['name'] as String? ?? '', {f['aci'] as String}),
                icon: const Icon(Icons.navigation_outlined, size: 18),
                label: const Text('On my way'),
              ),
              const SizedBox(width: 8),
              Flexible(
                child: OutlinedButton(
                  onPressed: () => _putSticker({'friend': f['aci']}, f['name'] as String? ?? ''),
                  child: Text(_stickerWords['friend'] as String? ?? '', overflow: TextOverflow.ellipsis),
                ),
              ),
            ]),
          ]),
        ),
      ),
    );
  }

  Widget _pickedCard((double, double) at) {
    final (lat, lon) = at;
    final places = ((view?['places'] as List?) ?? []).cast<Json>();
    final name = _placeName;
    Future<void> save(String kind) async {
      final n = kind == 'home'
          ? 'Home'
          : kind == 'work'
              ? 'Work'
              : name.text.trim();
      if (n.isEmpty) return _say('Give the place a name first.');
      await _run('map_add_place', {'name': n, 'kind': kind, 'lat': lat, 'lon': lon});
      name.clear();
      setState(() => picked = null);
    }

    return Positioned(
      left: 12,
      right: 12,
      bottom: 24,
      child: Material(
        color: Palette.modal.withAlpha(0xF7),
        borderRadius: BorderRadius.circular(12),
        child: Padding(
          padding: const EdgeInsets.all(14),
          child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: [
            Text('${lat.toStringAsFixed(5)}, ${lon.toStringAsFixed(5)}', style: TextStyle(color: Palette.muted, fontSize: 12)),
            const SizedBox(height: 8),
            FilledButton.icon(
              onPressed: () {
                setState(() => picked = null);
                _tripSheet({'kind': 'place', 'name': 'a spot on the map', 'lat': lat, 'lon': lon}, 'a spot on the map', {});
              },
              icon: const Icon(Icons.navigation_outlined, size: 18),
              label: const Text('On my way here'),
            ),
            const SizedBox(height: 8),
            OutlinedButton.icon(
              onPressed: () {
                setState(() => picked = null);
                _putSticker({'spot': [lat, lon]}, null);
              },
              icon: const Icon(Icons.emoji_emotions_outlined, size: 18),
              label: Text(_stickerWords['here'] as String? ?? ''),
            ),
            const SizedBox(height: 8),
            TextField(controller: name, decoration: const InputDecoration(hintText: 'Name this place', isDense: true)),
            const SizedBox(height: 8),
            Wrap(spacing: 8, children: [
              OutlinedButton(onPressed: () => save('custom'), child: const Text('Save')),
              if (!places.any((p) => p['kind'] == 'home')) TextButton(onPressed: () => save('home'), child: const Text('Home')),
              if (!places.any((p) => p['kind'] == 'work')) TextButton(onPressed: () => save('work'), child: const Text('Work')),
            ]),
          ]),
        ),
      ),
    );
  }

  Widget _bottomBar(Json v) {
    final trip = v['trip'] as Json?;
    final watchers = ((v['watchers'] as List?) ?? []).cast<Json>();
    final friends = (v['friends'] as List).cast<Json>();
    return Material(
      color: Palette.sidebar,
      child: SafeArea(
        top: false,
        child: Padding(
          padding: const EdgeInsets.fromLTRB(12, 8, 12, 8),
          child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
            if (trip != null)
              Row(children: [
                Icon(Icons.navigation, color: Palette.link, size: 18),
                const SizedBox(width: 8),
                Expanded(
                  child: Text(
                    'On my way to ${trip['name']}'
                    '${trip['distance_m'] != null ? ' · ${Pure.mapDistance(trip['distance_m'] as num)} as the crow flies' : ''}'
                    '${trip['eta_s'] != null ? ' · ${Pure.mapEta(trip['eta_s'] as int)}' : ''}',
                    style: TextStyle(color: Palette.header, fontSize: 13),
                  ),
                ),
                TextButton(onPressed: () => _run('map_end_trip'), child: const Text('End')),
              ]),
            for (final w in watchers)
              Padding(
                padding: const EdgeInsets.only(bottom: 4),
                child: Row(children: [
                  Icon(Icons.visibility_outlined, color: Palette.green, size: 16),
                  const SizedBox(width: 8),
                  Text('${w['name']} is looking at your location now', style: TextStyle(color: Palette.muted, fontSize: 12)),
                ]),
              ),
            SizedBox(
              height: 64,
              child: ListView(scrollDirection: Axis.horizontal, children: [
                for (final f in friends)
                  Padding(
                    padding: const EdgeInsets.only(right: 12),
                    child: InkWell(
                      onTap: () => _select(f),
                      child: Column(children: [
                        Container(
                            padding: const EdgeInsets.all(2),
                            decoration: BoxDecoration(color: ringColor(f), shape: BoxShape.circle),
                            child: _face(f['aci'] as String, f['name'] as String? ?? '', 36)),
                        Text(f['name'] as String? ?? '', style: TextStyle(color: Palette.text, fontSize: 11)),
                      ]),
                    ),
                  ),
                if (_stickers.isNotEmpty)
                  Padding(
                    padding: const EdgeInsets.only(right: 12),
                    child: InkWell(
                      onTap: _stickersSheet,
                      child: Column(children: [
                        CircleAvatar(radius: 20, backgroundColor: Palette.input, child: MapStickerFace(src: src, s: _stickers.first, size: 22)),
                        Text(_stickerWords['section'] as String? ?? '', style: TextStyle(color: Palette.text, fontSize: 11)),
                      ]),
                    ),
                  ),
                Padding(
                  padding: const EdgeInsets.only(right: 12),
                  child: InkWell(
                    onTap: _sharingSheet,
                    child: Column(children: [
                      CircleAvatar(radius: 20, backgroundColor: Palette.input, child: Icon(Icons.share_location, color: Palette.green)),
                      Text('Sharing', style: TextStyle(color: Palette.text, fontSize: 11)),
                    ]),
                  ),
                ),
              ]),
            ),
          ]),
        ),
      ),
    );
  }

  // ---------------------------------------------------------------- sheets

  String _sharing(Json? s) => Pure.mapShareLabel(s?['mode'] as String? ?? 'off', s?['until'] as int?);

  void _sharingSheet() {
    showModalBottomSheet<void>(
      context: context,
      isScrollControlled: true,
      builder: (ctx) => StatefulBuilder(builder: (ctx, set) {
        final shares = ((view?['shares'] as List?) ?? []).cast<Json>();
        final words = _pickWords;
        // Only one of our devices sends our location (by default a phone).
        final here = view?['source'] == true;
        return SafeArea(
          child: ConstrainedBox(
            constraints: BoxConstraints(maxHeight: MediaQuery.of(ctx).size.height * 0.7),
            child: ListView(shrinkWrap: true, padding: const EdgeInsets.all(16), children: [
              Text(words['section'] as String? ?? '', style: TextStyle(color: Palette.header, fontSize: 16, fontWeight: FontWeight.bold)),
              const SizedBox(height: 4),
              Text('Each friend separately. Turning the map off stops all of it and tells their maps.', style: TextStyle(color: Palette.muted, fontSize: 12)),
              if (!here) ...[
                const SizedBox(height: 12),
                Container(
                  padding: const EdgeInsets.all(12),
                  decoration: BoxDecoration(color: Palette.chip, borderRadius: BorderRadius.circular(8)),
                  child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                    Text('Shared from another of your devices', style: TextStyle(color: Palette.header, fontWeight: FontWeight.w600)),
                    const SizedBox(height: 4),
                    Text(
                        'Another device of yours sends your location, and who sees it is chosen there. This phone sends nothing and doesn’t look up where it is.',
                        style: TextStyle(color: Palette.muted, fontSize: 12)),
                    const SizedBox(height: 8),
                    FilledButton(
                      onPressed: () async {
                        if (!await _locationFirst()) return;
                        await _run('map_source', {'on': true});
                        if (_shareWith != null && ctx.mounted) {
                          Navigator.pop(ctx);
                          return _openShare();
                        }
                        set(() {});
                      },
                      child: const Text('Share my location from this phone'),
                    ),
                  ]),
                ),
                // Whom this device knows we share with may still be buzzed.
                for (final p in shares)
                  if (_buzzBeside(ctx, p) case final buzz?)
                    ListTile(
                      contentPadding: EdgeInsets.zero,
                      leading: _face(p['aci'] as String, p['name'] as String? ?? '', 36),
                      title: Text(p['name'] as String? ?? '', style: TextStyle(color: Palette.header)),
                      trailing: buzz,
                    ),
              ],
              if (here && !shares.any((s) => s['on'] == true))
                Padding(padding: const EdgeInsets.only(top: 12), child: Text(words['nobody'] as String? ?? '', style: TextStyle(color: Palette.muted))),
              if (here)
                for (final p in shares.where((s) => s['on'] == true))
                  ListTile(
                    contentPadding: EdgeInsets.zero,
                    leading: _face(p['aci'] as String, p['name'] as String? ?? '', 36),
                    title: Text(p['name'] as String? ?? '', style: TextStyle(color: Palette.header)),
                    // Which of the name they are, and whether our location
                    // gets to them, in core's words.
                    subtitle: p['detail'] == null && p['went'] == null
                        ? null
                        : Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                            for (final line in [p['detail'], p['went']])
                              if (line != null) Text(line as String, style: TextStyle(color: Palette.muted, fontSize: 12)),
                          ]),
                    trailing: Row(mainAxisSize: MainAxisSize.min, children: [
                      Text(_sharing(p), style: TextStyle(color: Palette.green, fontSize: 12)),
                      if (_buzzBeside(ctx, p) case final buzz?) buzz,
                    ]),
                    onTap: () {
                      Navigator.pop(ctx);
                      _editShare(p);
                    },
                  ),
              if (here)
                Padding(
                  padding: const EdgeInsets.only(top: 8),
                  child: OutlinedButton.icon(
                    key: const ValueKey('map-share-someone'),
                    onPressed: () {
                      Navigator.pop(ctx);
                      _shareWithSomeone();
                    },
                    icon: const Icon(Icons.person_search_outlined, size: 18),
                    label: Text(words['open'] as String? ?? ''),
                  ),
                ),
              const SizedBox(height: 12),
              if (here && !src.demo)
                TextButton(
                  onPressed: () async {
                    await _run('map_source', {'on': false});
                    set(() {});
                  },
                  child: Text('Stop sending my location from this phone', style: TextStyle(color: Palette.muted)),
                ),
              TextButton(
                onPressed: () async {
                  Navigator.pop(ctx);
                  await _run('map_enable', {'on': false});
                },
                child: Text('Turn off the friend map', style: TextStyle(color: Palette.danger)),
              ),
            ]),
          ),
        );
      }),
    );
  }

  /// Before a share or a trip starts: the phone's permission, one step at a
  /// time, each explained first (location_disclosure.dart). The demo asks
  /// too (see FriendMapHub).
  Future<bool> _locationFirst() async {
    final ok = await askForLocation(context, demo: src.demo, state: Whereabouts.state, ask: Whereabouts.ask);
    if (ok && src.demo) FriendMapHub.demoLocation = true;
    return ok;
  }

  void _editShare(Json person) {
    final aci = person['aci'] as String;
    showModalBottomSheet<void>(
      context: context,
      isScrollControlled: true,
      builder: (ctx) => StatefulBuilder(builder: (ctx, set) {
        final s = ((view?['shares'] as List?) ?? []).cast<Json>().where((x) => x['aci'] == aci).firstOrNull ?? {'mode': 'off'};
        final mode = s['mode'] as String? ?? 'off';
        final me = view?['me'] as Json?;
        Future<void> save(Map<String, dynamic> change) async {
          final next = {
            'aci': aci,
            'mode': mode,
            'until': s['until'],
            'frozen': s['frozen'],
            'place_names': s['place_names'] ?? false,
            'weather': s['weather'] ?? false,
            ...change,
          };
          if (mode == 'off' && next['mode'] != 'off' && !await _locationFirst()) return;
          await _run('map_share', next);
          set(() {});
        }

        // Core's editor: the modes, what each shows, how long, the extras
        // each allows (the desktop's too).
        final e = Pure.mapShareEditor(mode, s['until'] as int?, located: me != null);
        final howLong = (e['how_long'] as List).cast<Json>();
        final places = e['place_names'] as Map, weather = e['weather'] as Map;
        return SafeArea(
          child: Padding(
            padding: const EdgeInsets.all(16),
            child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
              Row(children: [
                _face(aci, person['name'] as String? ?? '', 36),
                const SizedBox(width: 10),
                Expanded(
                  child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                    Text('Share with ${person['name']}', style: TextStyle(color: Palette.header, fontSize: 16, fontWeight: FontWeight.bold)),
                    if (person['detail'] != null) Text(person['detail'] as String, style: TextStyle(color: Palette.muted, fontSize: 12)),
                  ]),
                ),
              ]),
              const SizedBox(height: 12),
              Wrap(spacing: 6, runSpacing: 6, children: [
                for (final m in (e['modes'] as List).cast<Json>())
                  ChoiceChip(
                    label: Text(m['label'] as String),
                    selected: m['chosen'] == true,
                    onSelected: m['enabled'] != true
                        ? null
                        : (_) => save({
                              'mode': m['mode'],
                              'frozen': m['mode'] == 'frozen' && me != null ? [me['lat'], me['lon']] : null,
                            }),
                  ),
              ]),
              const SizedBox(height: 6),
              Text(e['explain'] as String, style: TextStyle(color: Palette.muted, fontSize: 12)),
              if (howLong.isNotEmpty) ...[
                const SizedBox(height: 12),
                Wrap(spacing: 6, children: [
                  for (final h in howLong)
                    ChoiceChip(label: Text(h['label'] as String), selected: h['chosen'] == true, onSelected: (_) => save({'until': h['until']})),
                ]),
                SwitchListTile(
                  contentPadding: EdgeInsets.zero,
                  title: Text(places['label'] as String, style: TextStyle(color: Palette.text, fontSize: 14)),
                  value: s['place_names'] == true,
                  onChanged: places['enabled'] == true ? (on) => save({'place_names': on}) : null,
                ),
                SwitchListTile(
                  contentPadding: EdgeInsets.zero,
                  title: Text(weather['label'] as String, style: TextStyle(color: Palette.text, fontSize: 14)),
                  value: s['weather'] == true,
                  onChanged: weather['enabled'] == true ? (on) => save({'weather': on}) : null,
                ),
              ],
            ]),
          ),
        );
      }),
    );
  }

  void _tripSheet(Map<String, dynamic> dest, String name, Set<String> to) {
    showModalBottomSheet<void>(
      context: context,
      builder: (ctx) => StatefulBuilder(builder: (ctx, set) {
        return SafeArea(
          child: ListView(shrinkWrap: true, padding: const EdgeInsets.all(16), children: [
            Text('On my way to $name', style: TextStyle(color: Palette.header, fontSize: 16, fontWeight: FontWeight.bold)),
            const SizedBox(height: 4),
            Text('Who should know? They’ll see you precisely until you arrive or stop.', style: TextStyle(color: Palette.muted, fontSize: 12)),
            for (final p in people)
              CheckboxListTile(
                contentPadding: EdgeInsets.zero,
                title: Text(p['name'] as String? ?? '', style: TextStyle(color: Palette.text)),
                value: to.contains(p['aci']),
                onChanged: (on) => set(() => on == true ? to.add(p['aci'] as String) : to.remove(p['aci'])),
              ),
            const SizedBox(height: 8),
            FilledButton(
              onPressed: to.isEmpty
                  ? null
                  : () async {
                      Navigator.pop(ctx);
                      // A trip shares precisely until arrival: it needs the location.
                      if (!await _locationFirst()) return;
                      await _run('map_start_trip', {'dest': dest, 'to': to.toList()});
                    },
              child: const Text('Start'),
            ),
          ]),
        );
      }),
    );
  }

  void _placesSheet() {
    showModalBottomSheet<void>(
      context: context,
      isScrollControlled: true,
      builder: (ctx) => FutureBuilder(
        future: src.call('map_visits', {'limit': 20}),
        builder: (ctx, snap) {
          final places = ((view?['places'] as List?) ?? []).cast<Json>();
          final visits = ((snap.data as List?) ?? []).cast<Json>();
          return SafeArea(
            child: ConstrainedBox(
              constraints: BoxConstraints(maxHeight: MediaQuery.of(ctx).size.height * 0.7),
              child: ListView(shrinkWrap: true, padding: const EdgeInsets.all(16), children: [
                Text('Your places', style: TextStyle(color: Palette.header, fontSize: 16, fontWeight: FontWeight.bold)),
                Text('Long-press the map to save one. Friends see a place’s name only if you allow it for them.',
                    style: TextStyle(color: Palette.muted, fontSize: 12)),
                for (final p in places)
                  ListTile(
                    contentPadding: EdgeInsets.zero,
                    leading: Icon(
                        p['kind'] == 'home'
                            ? Icons.home_outlined
                            : p['kind'] == 'work'
                                ? Icons.work_outline
                                : Icons.place_outlined,
                        color: Palette.muted),
                    title: Text(p['name'] as String, style: TextStyle(color: Palette.header)),
                    onTap: () {
                      Navigator.pop(ctx);
                      _centre((p['lat'] as num).toDouble(), (p['lon'] as num).toDouble());
                    },
                    trailing: Row(mainAxisSize: MainAxisSize.min, children: [
                      TextButton(
                        onPressed: () {
                          Navigator.pop(ctx);
                          _tripSheet({'kind': 'place', 'name': p['name'], 'lat': p['lat'], 'lon': p['lon']}, p['name'] as String, {});
                        },
                        child: const Text('On my way'),
                      ),
                      IconButton(
                        tooltip: 'Remove',
                        icon: const Icon(Icons.close, size: 18),
                        onPressed: () {
                          Navigator.pop(ctx);
                          _run('map_remove_place', {'id': p['id']});
                        },
                      ),
                    ]),
                  ),
                const SizedBox(height: 12),
                Text('Recent visits', style: TextStyle(color: Palette.header, fontWeight: FontWeight.bold)),
                Text('Worked out on this phone from where you stay ten minutes or more. Never sent.', style: TextStyle(color: Palette.muted, fontSize: 12)),
                if (visits.isEmpty) Text('None yet.', style: TextStyle(color: Palette.muted)),
                for (final v in visits)
                  ListTile(
                    contentPadding: EdgeInsets.zero,
                    dense: true,
                    title: Text(v['place'] as String? ?? 'Unnamed spot', style: TextStyle(color: Palette.text)),
                    subtitle: Text(
                        v['end'] == null
                            ? 'Since ${Pure.mapAgo(v['start'] as int)}'
                            : '${Pure.mapAgo(v['start'] as int)} · ${((v['end'] as int) - (v['start'] as int)) ~/ 60000} min',
                        style: TextStyle(color: Palette.muted, fontSize: 12)),
                  ),
                TextButton(
                  onPressed: () {
                    Navigator.pop(ctx);
                    _run('map_clear_visits');
                  },
                  child: const Text('Clear visits'),
                ),
              ]),
            ),
          );
        },
      ),
    );
  }

  void _footprintSheet() {
    final f = (view?['footprint'] as Json?) ?? {};
    final e = f['around_explored'] as int?, t = f['around_total'] as int?;
    showModalBottomSheet<void>(
      context: context,
      builder: (ctx) => SafeArea(
        child: Padding(
          padding: const EdgeInsets.all(16),
          child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
            Text('Footprint', style: TextStyle(color: Palette.header, fontSize: 16, fontWeight: FontWeight.bold)),
            Text('The streets you’ve been to, kept on this phone only. Never sent.', style: TextStyle(color: Palette.muted, fontSize: 12)),
            const SizedBox(height: 12),
            Text('${((f['km2'] as num?) ?? 0).toStringAsFixed(2)} km²', style: TextStyle(color: Palette.header, fontSize: 28, fontWeight: FontWeight.bold)),
            Text('${f['cells'] ?? 0} squares of about 1 ha explored', style: TextStyle(color: Palette.muted, fontSize: 12)),
            if (e != null && t != null && t > 0)
              Text('${(e * 100 / t).toStringAsFixed(1)}% of the area around you explored', style: TextStyle(color: Palette.green)),
            const SizedBox(height: 8),
            Row(children: [
              TextButton(
                onPressed: () {
                  Navigator.pop(ctx);
                  _run('map_clear_footprint');
                },
                child: const Text('Clear footprint'),
              ),
            ]),
          ]),
        ),
      ),
    );
  }
}
