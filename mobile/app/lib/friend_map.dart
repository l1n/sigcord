// The friend map: friends who chose to share where they are, on an
// OpenFreeMap map drawn with a CustomPainter. Off until turned on, and
// nothing goes to anyone until they're picked one at a time. Core
// (guild_core::friend_map, through guild-ffi's map.rs) decides what goes
// to whom; this draws it and hands it the phone's location
// (Location.kt, Location.swift) when, and only as much as, it asks.

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/semantics.dart' show SemanticsBinding;
import 'package:flutter/services.dart';

import 'in_common.dart';
import 'location_disclosure.dart';
import 'map_canvas.dart';
import 'map_card.dart';
import 'map_gates.dart' show askTripRules;
import 'map_host.dart';
import 'map_looks.dart';
import 'map_meter.dart';
import 'map_names.dart';
import 'map_pins.dart';
import 'map_play/moments.dart';
import 'map_play/on_map.dart';
import 'map_play/pins.dart' show LookingLine;
import 'map_play/play.dart' show rowsOf;
import 'map_sheet.dart';
import 'map_slot_bursts.dart';
import 'map_slot_more.dart' show MapCredit;
import 'map_slot_settings.dart';
import 'map_slot_story_ring.dart';
import 'map_stage.dart';
import 'map_stickers.dart';
import 'people_picker.dart';
import 'pictures.dart';
import 'pure.dart';
import 'shake.dart' show ShakeToOpen;
import 'store.dart';
import 'system_bars.dart';
import 'theme.dart';

export 'map_host.dart' show MapSource, StoreMapSource;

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
  static MapMoments? _moments;
  static Timer? _poll;
  static bool mapOpen = false;

  /// Takes the map that's open to a friend, or to sharing with them.
  static void Function(Json person, bool share)? goTo;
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
    _moments?.stop();
    final moments = _moments = MapMoments(source,
        overlay: () => ShakeToOpen.instance.overlay, vibrate: Whereabouts.vibrate, busy: () => store.calls.showing);
    _sub = source.events.listen(moments.take);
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

Future<void> showFriendMap(BuildContext context, GuildStore store, {String open = '', String? at, Json? shareWith}) =>
    Navigator.of(context).push(MaterialPageRoute(
        builder: (ctx) => FriendMapScreen(
            source: StoreMapSource(store),
            open: open,
            at: at,
            shareWith: shareWith,
            // A server or group in common: leave the map for it.
            onOpen: (group, server) {
              Navigator.pop(ctx);
              openInCommon(store, group, server);
            })));

// ------------------------------------------------------------------ screen

class FriendMapScreen extends StatefulWidget {
  const FriendMapScreen({super.key, required this.source, this.open = '', this.at, this.shareWith, this.onOpen});
  final MapSource source;

  /// Whose card to open (a notification's friend).
  final String? at;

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

class _FriendMapScreenState extends State<FriendMapScreen> with TickerProviderStateMixin implements MapHost {
  @override
  MapSource get src => widget.source;
  Json? _view;
  @override
  Json get view => _view ?? const {};
  @override
  late final MapStage stage = MapStage(this)..addListener(_onFrame);
  late final MapTiles tiles = MapTiles(src.tile);
  @override
  List<MapFriend> friends = const [];
  /// Whose map it is, linked, as their licences ask: (words, URL).
  List<(String, String)> credits = [];
  /// Why the map isn't loading, in guild-map's words.
  String? trouble;
  final photos = <String, Uint8List?>{};
  @override
  String? selected;
  (double, double)? picked;
  bool fog = false;
  List<(int, int)> fogCells = [];
  (int, int, int, int)? _fogBox;
  String? banner;
  Timer? _bannerTimer, _tick;
  StreamSubscription<Json>? _events;
  Size size = Size.zero;
  final _keys = FocusNode();
  final _list = GlobalKey<MapSheetState>();
  /// How tall the open card is (0: the sheet at rest).
  double _cardTall = 0;

  /// From here what friends send fits beside Back: its own 480 and Back's
  /// room on both sides.
  static const _wide = 608.0;

  /// How far down Back, the banners and what friends send reach.
  double _topTall = 48;
  bool showOnboarding = false;
  /// The sticker whose card is open: (whose, id).
  (String?, int)? _sticker;
  /// One of ours being dragged, and where it's held.
  (int, double, double)? _held;
  /// [FriendMapScreen.shareWith], until their settings have opened.
  late Json? _shareWith = widget.shareWith;
  // Outlives rebuilds (the view refreshes every 2 s).
  final _placeName = TextEditingController();
  late final _looks = MapLooks.of(src);
  late final _names = MapNames(stage, (view) => src.call('map_names', view), this);

  /// The friends sheet is pulled up.
  bool _raised = false;

  /// Whose map it is: read on opening, and folded to an "i" once the map's
  /// touched or after five seconds, as OpenStreetMap's guidelines have it
  /// (docs/design/friend-map.md, Credits).
  bool _credited = true;
  Timer? _fold;

  /// Our route, while we draw behind the phone's bars (system_bars.dart).
  ModalRoute<Object?>? _route;
  bool _through = false;

  @override
  void initState() {
    super.initState();
    FriendMapHub.mapOpen = true;
    MapMeter.listen();
    FriendMapHub.goTo = _goTo;
    _events = src.events.listen((e) {
      // Bursts, asks and shaken meetings show as themselves (map_play).
      final itself = const {'burst', 'ask'}.contains(e['event']) || e['shaken'] == true;
      if (e['title'] != null && !itself) say(Pure.facts([e['title'] as String?, e['body'] as String?]));
      _reload();
    });
    _tick = Timer.periodic(const Duration(seconds: 2), (_) => _reload());
    showOnboarding = widget.open == 'friend-map-onboarding';
    _looks.addListener(_dressed);
    tiles.addListener(_names.more);
    _reload().then((_) {
      _openState();
      if (widget.at case final at? when mounted && friends.any((f) => f.aci == at)) select(at);
      _openShare();
    });
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final route = ModalRoute.of(context);
    if (route != _route) {
      _route?.animation?.removeStatusListener(_arrived);
      _route = route;
      route?.animation?.addStatusListener(_arrived);
    }
    // Something was put over us, or taken away.
    WidgetsBinding.instance.addPostFrameCallback((_) => _bars());
  }

  void _arrived(AnimationStatus _) => _bars();
  void _dressed() => setState(() {});

  void _foldCredits() {
    _fold?.cancel();
    if (_credited && mounted) setState(() => _credited = false);
  }

  /// Behind the phone's bars once we're the screen showing: during the way
  /// in or out the screen beneath keeps its shape, and a whole screen over
  /// us (a call) keeps clear of them as ever.
  void _bars() {
    var on = mounted && _route?.animation?.status == AnimationStatus.completed;
    if (on && !_route!.isCurrent) {
      Navigator.of(context).popUntil((top) {
        on = top is PopupRoute;
        return true;
      });
    }
    if (on == _through) return;
    _through = on;
    SystemBars.through.value += on ? 1 : -1;
  }

  @override
  void dispose() {
    FriendMapHub.mapOpen = false;
    if (FriendMapHub.goTo == _goTo) FriendMapHub.goTo = null;
    _route?.animation?.removeStatusListener(_arrived);
    if (_through) scheduleMicrotask(() => SystemBars.through.value--);
    if (selected != null) src.call('map_watch', {'aci': selected, 'on': false}).catchError((_) => null);
    _fold?.cancel();
    _looks.removeListener(_dressed);
    _names.dispose();
    stage.dispose();
    tiles.dispose();
    _events?.cancel();
    _tick?.cancel();
    _bannerTimer?.cancel();
    _placeName.dispose();
    _keys.dispose();
    super.dispose();
  }

  void _goTo(Json person, bool share) {
    // What's over the map (a story, a sheet) gives way.
    if (_route case final r?) Navigator.of(context).popUntil((top) => top == r);
    if (share) return shareWith(person);
    if (friends.any((f) => f.aci == person['aci'])) select(person['aci'] as String);
  }

  Future<void> _openState() async {
    if (_view == null || !mounted) return;
    switch (widget.open) {
      case 'friend-map-pin':
        final ada = friends.where((f) => f.name == 'Ada').firstOrNull;
        if (ada != null) select(ada.aci);
      case 'friend-map-share':
        final grace = (await _pick('Grace')).firstOrNull;
        if (grace != null && mounted) shareWith(grace);
      case 'friend-map-sticker':
        final mine = _stickers.where((s) => s['movable'] == true).firstOrNull;
        if (mine != null) _openSticker(mine);
      case 'friend-map-sticker-put':
        sticker({'spot': [stage.camera.lat, stage.camera.lon]}, null);
      case 'friend-map-places':
        places();
      case 'friend-map-footprint':
        setState(() => fog = true);
        footprint();
    }
  }

  /// Whom core offers to share with, for what's typed.
  Future<List<Json>> _pick(String query) async => ((await src.call('map_pick', {'query': query})) as List? ?? const []).cast<Json>();

  /// The settings asked for on opening, once the map is on and this phone
  /// is the one that shares.
  Future<void> _openShare() async {
    final who = _shareWith, v = _view;
    if (who == null || !mounted || v == null || v['enabled'] != true) return;
    if (v['source'] != true) return sharing();
    _shareWith = null;
    var person = who;
    try {
      person = (await _pick('')).where((p) => p['aci'] == who['aci']).firstOrNull ?? who;
    } catch (_) {}
    if (mounted) shareWith(person);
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
      face: (p) => face(p['aci'] as String, p['name'] as String? ?? '', 36),
    );
    if (p != null && mounted) shareWith(p);
  }

  Json get _pickWords => (view['pick_words'] as Map?)?.cast<String, dynamic>() ?? const {};

  Future<void> _reload() async {
    try {
      final r = await src.call('map_view') as Json;
      if (!mounted) return;
      setState(() {
        _view = (r['view'] as Map).cast<String, dynamic>();
        friends = [for (final f in ((view['friends'] as List?) ?? const []).cast<Json>()) MapFriend(f)];
        credits = [for (final c in ((r['credits'] as List?) ?? const []).cast<List>()) (c[0] as String, c[1] as String)];
        trouble = r['trouble'] as String?;
        if (selected != null && !friends.any((f) => f.aci == selected)) selected = null;
      });
      double n(Json j, String k) => (j[k] as num).toDouble();
      final me = view['me'] as Json?;
      stage.pins = [
        if (me != null) {'key': mapMe, 'lat': n(me, 'lat'), 'lon': n(me, 'lon'), 'name': Pure.mapWord('you')},
        for (final f in friends)
          if (f.onMap) {'key': f.aci, 'lat': f.lat, 'lon': f.lon, 'heading': (f.look['heading'] as num?)?.toDouble(), 'name': f.name, 'line': f.look['pin'] ?? ''},
      ];
      photos.keys.toList().forEach(_askPhoto);
      if (fog) _loadFog();
    } catch (_) {}
  }

  @override
  void say(String text) {
    if (!mounted) return;
    _bannerTimer?.cancel();
    setState(() => banner = text);
    _bannerTimer = Timer(const Duration(seconds: 6), () {
      if (mounted) setState(() => banner = null);
    });
  }

  /// Whether it worked; if not, it's said why.
  @override
  Future<bool> run(String method, [Map<String, dynamic> params = const {}]) async {
    var ok = true;
    try {
      await src.call(method, params);
    } catch (e) {
      ok = false;
      if (mounted) say('$e');
    }
    await _reload();
    return ok;
  }

  @override
  Future<void> buzz(String aci) async {
    unawaited(HapticFeedback.mediumImpact());
    String said;
    try {
      said = await src.call('map_buzz', {'aci': aci}) as String? ?? '';
    } catch (e) {
      said = '$e';
    }
    if (mounted) say(said);
    await _reload();
  }

  /// Buzz, beside someone we share with who has no card to have it on
  /// (core's `can_buzz`). It closes the sheet, which covers the answer.
  Widget? _buzzBeside(BuildContext sheet, Json? share) => share?['can_buzz'] != true
      ? null
      : TextButton(
          onPressed: () {
            Navigator.pop(sheet);
            buzz(share!['aci'] as String);
          },
          child: const Text('Buzz'),
        );

  // ---------------------------------------------------------------- the map

  void _onFrame() {
    if (fog && !stage.moving && stage.camera.tileBox(15, size) != _fogBox) _loadFog();
  }

  Future<void> _loadFog() async {
    if (size.isEmpty) return;
    final (x0, y0, x1, y1) = _fogBox = stage.camera.tileBox(15, size);
    if ((x1 - x0) * (y1 - y0) > 400000) return;
    try {
      final cells =
          (await src.call('map_footprint', {'x0': x0, 'y0': y0, 'x1': x1, 'y1': y1}) as List).map((c) => ((c as List)[0] as int, c[1] as int)).toList();
      if (mounted) setState(() => fogCells = cells);
    } catch (_) {}
  }

  /// Fly to a friend and stay with them, their card open; null: let go.
  @override
  void select(String? aci) {
    if (aci != selected) {
      final old = selected;
      // Looking at a friend's pin makes them live while we look.
      if (old != null) src.call('map_watch', {'aci': old, 'on': false}).catchError((_) => null);
      if (aci != null) {
        src.call('map_watch', {'aci': aci, 'on': true}).catchError((_) => null);
        HapticFeedback.selectionClick();
      }
    }
    // From a message half written; and arrow keys come to us.
    _keys.requestFocus();
    setState(() {
      selected = aci;
      picked = null;
      _sticker = null;
      _raised = false;
      if (aci == null) _cardTall = 0;
    });
    stage.act('follow', {'key': aci});
  }

  void _step(int by) {
    final i = friends.indexWhere((f) => f.aci == selected);
    if (friends.isEmpty) return;
    select(friends[(i < 0 && by > 0 ? 0 : i + by) % friends.length].aci);
  }

  /// Whatever's open over the map.
  bool get _open => selected != null || picked != null || _sticker != null;

  @override
  bool get quiet => _open || _raised;

  /// Back and Escape: a card closes, the friends' list goes down again, and
  /// only then is the map left.
  void _back() => _open ? _shut() : _list.currentState?.lower();

  void _shut() {
    stage.act('close');
    if (_open) select(null);
  }

  void _pickSpot(Offset at) {
    select(null);
    setState(() => picked = stage.camera.fromScreen(at, size));
  }

  Uint8List? _photo(String aci) {
    if (photos.containsKey(aci)) return photos[aci];
    photos[aci] = null;
    _askPhoto(aci);
    return null;
  }

  /// Asked again with each reload: one that wasn't to be had yet, or has
  /// changed, comes by itself. (The source remembers the answer.)
  void _askPhoto(String aci) {
    src.avatar(aci).then((b) {
      if (b != null && mounted && !identical(b, photos[aci])) setState(() => photos[aci] = b);
    }).catchError((_) {});
  }

  @override
  Widget face(String aci, String name, double size, {Color? ring}) {
    final p = _photo(aci);
    final photo = CircleAvatar(
      radius: size / 2,
      backgroundColor: avatarColor(aci),
      backgroundImage: p == null ? null : filling(MemoryImage(p), size, context),
      child: p == null ? Text(initialOf(name), style: TextStyle(color: Colors.white, fontSize: size * 0.4, fontWeight: FontWeight.bold)) : null,
    );
    return ring == null ? photo : MapStoryRing(host: this, aci: aci, size: size, color: ring, child: photo);
  }

  @override
  OpenPlace? get onOpen => widget.onOpen;

  // ---------------------------------------------------------------- build

  @override
  Widget build(BuildContext context) {
    final v = _view;
    if (v == null) return Scaffold(appBar: AppBar(title: Text(Pure.mapWord('title'))), body: const Center(child: CircularProgressIndicator()));
    if (v['enabled'] != true || showOnboarding) {
      return Scaffold(appBar: AppBar(title: Text(Pure.mapWord('title'))), body: SafeArea(child: _onboarding(v['enabled'] == true)));
    }
    final dark = _looks.now.dark, bar = Palette.current.dark ? Brightness.light : Brightness.dark;
    return PopScope(
      canPop: !quiet,
      onPopInvokedWithResult: (popped, _) {
        if (!popped) _back();
      },
      child: AnnotatedRegion<SystemUiOverlayStyle>(
        // The clock is on the map; the lower bar on our sheet, whose colour
        // shows through it (system_bars.dart).
        value: SystemUiOverlayStyle(
          statusBarColor: Colors.transparent,
          statusBarIconBrightness: dark ? Brightness.light : Brightness.dark,
          statusBarBrightness: dark ? Brightness.dark : Brightness.light,
          systemNavigationBarColor: Colors.transparent,
          systemNavigationBarDividerColor: Colors.transparent,
          systemNavigationBarIconBrightness: bar,
          systemNavigationBarContrastEnforced: false,
        ),
        child: CallbackShortcuts(
          bindings: {
            const SingleActivator(LogicalKeyboardKey.arrowRight): () => _step(1),
            const SingleActivator(LogicalKeyboardKey.arrowLeft): () => _step(-1),
            const SingleActivator(LogicalKeyboardKey.escape): () => quiet ? _back() : Navigator.maybePop(context),
          },
          child: Focus(
            focusNode: _keys,
            autofocus: true,
            includeSemantics: false,
            child: Scaffold(resizeToAvoidBottomInset: false, body: _map(v)),
          ),
        ),
      ),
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
    final words = ListView(padding: const EdgeInsets.all(20), children: [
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
          'Where you are (as you chose), how accurate, when, your battery, speed and heading; the weather and your place’s name only if you turn those on for them. Frozen, only the spot and since when; as a ghost, only that you’re on the map.'),
      point(Icons.phone_android, 'What stays on this phone',
          'Your places, the visits worked out from them, and your footprint (the streets you’ve explored) are never sent.'),
      point(Icons.public, 'Map tiles and weather',
          'Once it’s on, map tiles come from OpenFreeMap, which sees your IP address and the area you look at, as with any web map. Weather, if you share it, comes from Open-Meteo for a spot rounded to about 10 km.'),
      for (final l in rowsOf(view['intro']))
        point(const {'pick': Icons.group_outlined, 'looking': Icons.visibility_outlined, 'story': Icons.auto_stories_outlined, 'stop': Icons.pan_tool_outlined}[l['icon']] ?? Icons.info_outline,
            l['title'] as String, l['text'] as String),
    ]);
    // In view however much there is to read, and however large it is.
    return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      Expanded(child: words),
      Divider(height: 1, color: Palette.divider),
      Padding(
        padding: const EdgeInsets.fromLTRB(20, 12, 20, 12),
        child: FilledButton(
          onPressed: () async {
            if (!enabled) await run('map_enable', {'on': true});
            setState(() => showOnboarding = false);
            _openShare();
          },
          child: Text(enabled ? 'Continue' : 'Turn on the friend map', textAlign: TextAlign.center),
        ),
      ),
    ]);
  }

  Widget _map(Json v) {
    final me = v['me'] as Json?;
    final trip = v['trip'] as Json?;
    final still = MediaQuery.disableAnimationsOf(context);
    return LayoutBuilder(builder: (context, box) {
      size = Size(box.maxWidth, box.maxHeight);
      final clear = MediaQuery.paddingOf(context);
      final low = _cardTall > 0 && _open ? _cardTall : MapSheet.rest(context) + clear.bottom;
      stage.layout(size, EdgeInsets.fromLTRB(clear.left, clear.top + 8 + _topTall, clear.right, low), still: still, corner: 4 + _round(me).length * 56, text: MediaQuery.textScalerOf(context).scale(13) / 13);
      if (_credited) _fold ??= Timer(const Duration(seconds: 5), _foldCredits);
      final circles = <(double, double, double, Color)>[];
      if (me != null) {
        circles.add(((me['lat'] as num).toDouble(), (me['lon'] as num).toDouble(), (me['acc'] as num).toDouble(), Palette.accent.withAlpha(0x26)));
      }
      for (final MapFriend(json: f) in friends) {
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
      final ground = MapGround(
        fog: fog ? fogCells : null,
        circles: circles,
        route: route,
        look: _looks.now,
        fogColor: Palette.rail.withAlpha(0xB3),
        routeColor: Palette.accent,
      );
      final glide = still ? Duration.zero : const Duration(milliseconds: 220);
      final friend = friends.where((f) => f.aci == selected).firstOrNull;
      final card = friend != null
          ? MapCard(host: this, friend: friend, onStep: _step)
          : picked != null
              ? MapPanel(child: _pickedCard(picked!))
              : switch (_opened) {
                  final s? => MapPanel(child: MapStickerCard(src: src, s: s, run: run, onClose: () => setState(() => _sticker = null))),
                  _ => null,
                };
      return Stack(children: [
        Positioned.fill(
          child: MapTouch(
            stage: stage,
            onTap: _shut,
            onLongPress: _pickSpot,
            onTouch: _foldCredits,
            child: Stack(children: [
              Positioned.fill(child: MapCanvas(stage: stage, tiles: tiles, ground: ground)),
              Positioned.fill(child: MapNamesView(names: _names, look: _looks.now)),
              Positioned.fill(
                child: MapPins(
                  host: this,
                  onOpen: (keys) {
                    HapticFeedback.selectionClick();
                    stage.act('open', {'keys': keys});
                  },
                  under: [for (final s in _stickers) () => _stickerOnMap(s, size) ?? const SizedBox.shrink()],
                ),
              ),
            ]),
          ),
        ),
        Positioned.fill(
          child: MapEdges(
            host: this,
            onSeveral: (keys) {
              HapticFeedback.selectionClick();
              stage.act('fit', {'keys': keys});
            },
          ),
        ),
        // Whose it is, always in sight, and the controls a thumb reaches.
        AnimatedPositioned(
          duration: glide,
          curve: Curves.easeOut,
          left: clear.left + 12,
          right: clear.right + 12,
          bottom: low + 4,
          child: _controls(v, me),
        ),
        Positioned(
          left: clear.left + 12,
          right: clear.right + 12,
          top: clear.top + 8,
          child: Measured(
            onSize: (s) {
              if (s.height != _topTall) setState(() => _topTall = s.height);
            },
            child: Column(mainAxisSize: MainAxisSize.min, children: [
              _top(v),
              if (size.width < _wide) ...[const SizedBox(height: 8), MapIncoming(host: this)],
            ]),
          ),
        ),
        if (card == null)
          Positioned.fill(child: MapSheet(key: _list, host: this, onPlace: (lat, lon) => stage.go(lat, lon), onRaised: (up) => setState(() => _raised = up)))
        else
          Positioned(
            left: 0,
            right: 0,
            bottom: 0,
            child: Measured(
              onSize: (s) {
                if (_open && s.height != _cardTall) setState(() => _cardTall = s.height);
              },
              child: card,
            ),
          ),
        Positioned.fill(child: MapBursts(host: this)),
      ]);
    });
  }

  /// Back, and what's worth saying over the map.
  Widget _top(Json v) {
    final trip = v['trip'] as Json?;
    Widget pill(Widget child, {Color? color}) => Padding(
          padding: const EdgeInsets.only(bottom: 6),
          child: Material(
            color: color ?? Palette.menu,
            elevation: 3,
            borderRadius: BorderRadius.circular(20),
            child: Padding(padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 8), child: child),
          ),
        );
    Widget words(String t, {Color? color}) => Text(t, style: TextStyle(color: color ?? Palette.header, fontSize: 13), textAlign: TextAlign.center);
    return Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
      MapButton(icon: const Icon(Icons.arrow_back), tip: Pure.mapWord('back'), onTap: () => Navigator.maybePop(context)),
      const SizedBox(width: 8),
      Expanded(
        child: Column(mainAxisSize: MainAxisSize.min, children: [
          const SizedBox(height: 6),
          if (trip != null)
            pill(Row(mainAxisSize: MainAxisSize.min, children: [
              Icon(Icons.navigation, color: Palette.link, size: 18),
              const SizedBox(width: 8),
              Flexible(
                child: Text(
                  'On my way to ${trip['name']}'
                  '${trip['distance_m'] != null ? ' · ${Pure.mapDistance(trip['distance_m'] as num)} as the crow flies' : ''}'
                  '${trip['eta_s'] != null ? ' · ${Pure.mapEta(trip['eta_s'] as int)}' : ''}',
                  style: TextStyle(color: Palette.header, fontSize: 13),
                ),
              ),
              TextButton(onPressed: () => run('map_end_trip'), child: const Text('End')),
            ])),
          if (v['looking'] case final String looking) pill(LookingLine(line: looking, who: rowsOf(v['watchers']), face: face)),
          // White on green, as on every fill.
          if (v['capture'] == 'live') pill(words('Live: sharing every few seconds', color: Colors.white), color: Palette.green),
          if (trouble != null) pill(words(trouble!)),
          if (banner != null) pill(words(banner!)),
          if (size.width >= _wide) MapIncoming(host: this),
        ]),
      ),
      // As wide as Back, so what's between is in the middle.
      const SizedBox(width: 56),
    ]);
  }

  /// The round buttons in the corner, from the top (North's, while the map's
  /// turned, is over them all). The stage keeps everyone clear of as many
  /// as there are.
  List<Widget> _round(Json? me) {
    void zoom(double by) => stage.act('zoom', {'by': by, 'x': size.width / 2, 'y': size.height / 2, 'glide': true});
    return [
      // Fingers zoom; whoever can't pinch gets buttons.
      if (SemanticsBinding.instance.semanticsEnabled) ...[
        MapButton(icon: const Icon(Icons.add), tip: Pure.mapWord('zoom_in'), onTap: () => zoom(1)),
        MapButton(icon: const Icon(Icons.remove), tip: Pure.mapWord('zoom_out'), onTap: () => zoom(-1)),
      ],
      // A spot is held; with a screen reader on, the one in the middle of
      // what's in sight, where a place gone to stands.
      if (MediaQuery.accessibleNavigationOf(context))
        MapButton(icon: const Icon(Icons.add_location_alt_outlined), tip: Pure.mapWord('pick_middle'), onTap: () => _pickSpot(stage.covered.deflateSize(size).center(stage.covered.topLeft))),
      MapButton(icon: const Icon(Icons.layers_outlined), tip: Pure.mapWord('settings'), onTap: () => showMapSettings(context, this)),
      if (me != null)
        MapButton(
          icon: const Icon(Icons.my_location),
          tip: Pure.mapWord('locate'),
          onTap: () {
            HapticFeedback.selectionClick();
            if (_open) _shut();
            stage.act('follow', {'key': mapMe});
          },
        ),
    ];
  }

  Widget _controls(Json v, Json? me) {
    return Row(crossAxisAlignment: CrossAxisAlignment.end, children: [
      Expanded(
        child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
          Material(
            color: Palette.menu,
            elevation: 3,
            borderRadius: BorderRadius.circular(24),
            clipBehavior: Clip.antiAlias,
            child: Semantics(button: true, child: InkWell(
              key: const ValueKey('map-sharing'),
              onTap: sharing,
              child: Padding(
                padding: const EdgeInsets.fromLTRB(14, 13, 18, 13),
                child: Row(mainAxisSize: MainAxisSize.min, children: [
                  Icon(Icons.share_location, color: Palette.green, size: 22),
                  const SizedBox(width: 8),
                  Flexible(
                    child: Text(Pure.mapWord('sharing'),
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        // It floats over the map: larger, but not over all of it.
                        textScaler: MediaQuery.textScalerOf(context).clamp(maxScaleFactor: MapStage.buttonText),
                        style: TextStyle(color: Palette.header, fontSize: 14, fontWeight: FontWeight.w700)),
                  ),
                ]),
              ),
            )),
          ),
          const SizedBox(height: 6),
          if (_credited)
            Container(
              padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 2),
              decoration: BoxDecoration(color: Palette.chat.withAlpha(0xCC), borderRadius: BorderRadius.circular(6)),
              child: Wrap(spacing: 6, children: [for (final (text, url) in credits) MapCredit(text, url)]),
            )
          else
            IconButton(
              key: const ValueKey('map-credits'),
              tooltip: Pure.mapWord('credits'),
              visualDensity: VisualDensity.compact,
              padding: EdgeInsets.zero,
              constraints: const BoxConstraints.tightFor(width: 44, height: 24),
              alignment: Alignment.centerLeft,
              icon: Icon(Icons.info_outline, size: 18, color: _looks.now.dark ? Colors.white70 : Colors.black54),
              onPressed: () => setState(() => _credited = true),
            ),
        ]),
      ),
      Column(mainAxisSize: MainAxisSize.min, children: [
        ListenableBuilder(
          listenable: stage,
          builder: (context, _) => stage.camera.bearing == 0
              ? const SizedBox.shrink()
              : Padding(
                  padding: const EdgeInsets.only(bottom: 8),
                  child: MapButton(
                      icon: Transform.rotate(angle: stage.camera.turn, child: const Icon(Icons.navigation)), tip: Pure.mapWord('north'), onTap: () => stage.act('north')),
                ),
        ),
        for (final (i, b) in _round(me).indexed) ...[if (i > 0) const SizedBox(height: 8), b],
      ]),
    ]);
  }

  // -------------------------------------------------------------- stickers

  List<Json> get _stickers => ((view['stickers'] as List?) ?? const []).cast<Json>();
  Json get _stickerWords => (view['sticker_words'] as Json?) ?? const {};
  Json? get _opened => _sticker == null ? null : _stickers.where((s) => (s['from'], s['id']) == _sticker).firstOrNull;

  void _openSticker(Json s) {
    select(null);
    setState(() {
      picked = null;
      _sticker = (s['from'] as String?, s['id'] as int);
    });
  }

  @override
  void sticker(Json at, String? pin) =>
      showPutSticker(context, src: src, at: at, pin: pin, nobody: ((view['sticker_friends'] as List?) ?? const []).isEmpty, who: (to, changed) => _ticks('sticker', to, changed), run: run);

  /// A tap opens its card; a drag moves one of ours at a spot.
  Widget? _stickerOnMap(Json s, Size size) {
    final held = _held != null && s['from'] == null && _held!.$1 == s['id'] ? (_held!.$2, _held!.$3) : null;
    if (held == null && s['lat'] == null) return null;
    final (lat, lon) = held ?? ((s['lat'] as num).toDouble(), (s['lon'] as num).toDouble());
    final px = (s['px'] as num).toDouble(), half = px / 2;
    final at = stage.camera.toScreen(lat, lon, size);
    final p = at + Offset((s['dx'] as num).toDouble(), (s['dy'] as num).toDouble());
    if (p.dx < -half || p.dy < -half || p.dx > size.width + half || p.dy > size.height + half) return null;
    final movable = s['movable'] == true;
    final id = s['id'] as int;
    return Positioned(
      key: ValueKey('map-sticker-${s['from'] ?? 'me'}-$id'),
      left: p.dx - half - 2,
      top: p.dy - half - 2,
      child: Semantics(button: true, label: s['title'] as String?, excludeSemantics: true, onTap: () => _openSticker(s), child: GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTap: () {
          HapticFeedback.selectionClick();
          _openSticker(s);
        },
        onPanUpdate: !movable
            ? null
            : (d) => setState(() {
                  final from = _held?.$1 == id ? (_held!.$2, _held!.$3) : (lat, lon);
                  final (la, lo) = stage.camera.fromScreen(stage.camera.toScreen(from.$1, from.$2, size) + d.delta, size);
                  _held = (id, la, lo);
                }),
        onPanEnd: !movable
            ? null
            : (_) async {
                final h = _held;
                if (h == null) return;
                await run('map_move_sticker', {'id': id, 'lat': h.$2, 'lon': h.$3});
                if (mounted && _held == h) setState(() => _held = null);
              },
        child: Container(
          decoration: BoxDecoration(
              borderRadius: BorderRadius.circular(10), border: Border.all(width: 2, color: (s['from'], id) == _sticker ? Palette.accent : Colors.transparent)),
          child: MapStickerFace(src: src, s: s, size: px),
        ),
      )),
    );
  }

  /// All of them, with those whose pin isn't on the map.
  @override
  void stickers() {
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
                if (s['lat'] != null) stage.go((s['lat'] as num).toDouble(), (s['lon'] as num).toDouble());
                _openSticker(s);
              },
            ),
        ]),
      ),
    );
  }

  Widget _pickedCard((double, double) at) {
    final (lat, lon) = at;
    final places = ((view['places'] as List?) ?? []).cast<Json>();
    final name = _placeName;
    Future<void> save(String kind) async {
      final n = kind == 'home'
          ? 'Home'
          : kind == 'work'
              ? 'Work'
              : name.text.trim();
      if (n.isEmpty) return say('Give the place a name first.');
      await run('map_add_place', {'name': n, 'kind': kind, 'lat': lat, 'lon': lon});
      name.clear();
      setState(() => picked = null);
    }

    return Padding(
          padding: const EdgeInsets.fromLTRB(16, 0, 16, 12),
          child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: [
            Text('${lat.toStringAsFixed(5)}, ${lon.toStringAsFixed(5)}', style: TextStyle(color: Palette.muted, fontSize: 12)),
            const SizedBox(height: 8),
            FilledButton.icon(
              onPressed: () {
                setState(() => picked = null);
                trip({'kind': 'place', 'name': 'a spot on the map', 'lat': lat, 'lon': lon}, 'a spot on the map', {});
              },
              icon: const Icon(Icons.navigation_outlined, size: 18),
              label: const Text('On my way here'),
            ),
            const SizedBox(height: 8),
            OutlinedButton.icon(
              onPressed: () {
                setState(() => picked = null);
                sticker({'spot': [lat, lon]}, null);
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
        );
  }

  // ---------------------------------------------------------------- sheets

  String _sharing(Json? s) => Pure.mapShareLabel(s?['mode'] as String? ?? 'off', s?['until'] as int?);

  @override
  void sharing() {
    showModalBottomSheet<void>(
      context: context,
      isScrollControlled: true,
      builder: (ctx) => StatefulBuilder(builder: (ctx, set) {
        final shares = ((view['shares'] as List?) ?? []).cast<Json>();
        final words = _pickWords;
        // Only one of our devices sends our location (by default a phone).
        final here = view['source'] == true;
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
                        await run('map_source', {'on': true});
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
                      leading: face(p['aci'] as String, p['name'] as String? ?? '', 36),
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
                    leading: face(p['aci'] as String, p['name'] as String? ?? '', 36),
                    title: Text(p['name'] as String? ?? '', style: TextStyle(color: Palette.header)),
                    // Which of the name they are, and whether our location
                    // gets to them, in core's words.
                    subtitle: p['detail'] == null && p['went'] == null && p['rule'] == null
                        ? null
                        : Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                            for (final line in [p['detail'], p['went'], p['rule']])
                              if (line != null) Text(line as String, style: TextStyle(color: Palette.muted, fontSize: 12)),
                          ]),
                    trailing: Row(mainAxisSize: MainAxisSize.min, children: [
                      // Longer words wrap, and leave the name its room.
                      ConstrainedBox(
                        constraints: BoxConstraints(maxWidth: MediaQuery.sizeOf(ctx).width * 0.4),
                        child: Text(_sharing(p), textAlign: TextAlign.end, style: TextStyle(color: Palette.green, fontSize: 12)),
                      ),
                      if (_buzzBeside(ctx, p) case final buzz?) buzz,
                    ]),
                    onTap: () {
                      Navigator.pop(ctx);
                      shareWith(p);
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
                    await run('map_source', {'on': false});
                    set(() {});
                  },
                  child: Text('Stop sending my location from this phone', style: TextStyle(color: Palette.muted)),
                ),
              TextButton(
                onPressed: () async {
                  Navigator.pop(ctx);
                  await run('map_enable', {'on': false});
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

  @override
  void shareWith(Json person) => openShareChooser(this, person, first: _locationFirst);

  /// The app's people picker in a form that ticks several. Those ticked
  /// stay listed, whatever's searched.
  Widget _ticks(String form, Set<String> to, void Function() changed) => PeoplePicker(
        hint: _pickWords['search'] as String? ?? '',
        empty: _pickWords['empty'] as String? ?? '',
        find: (q) async => ((await src.call('map_tick', {'for': form, 'query': q, 'ticked': to.toList()})) as List? ?? const []).cast<Json>(),
        face: (p) => face(p['aci'] as String, p['name'] as String? ?? '', 36),
        picked: to,
        maxHeight: 240,
        onTap: (p) {
          if (!to.remove(p['aci'])) to.add(p['aci'] as String);
          changed();
        },
      );

  @override
  void trip(Map<String, dynamic> dest, String name, Set<String> to) {
    showModalBottomSheet<void>(
      context: context,
      isScrollControlled: true,
      builder: (ctx) => StatefulBuilder(builder: (ctx, set) {
        Widget pad(Widget child) => Padding(padding: const EdgeInsets.symmetric(horizontal: 16), child: child);
        return SafeArea(
          child: SingleChildScrollView(
            // Above the keyboard.
            padding: EdgeInsets.only(top: 16, bottom: 16 + MediaQuery.viewInsetsOf(ctx).bottom),
            child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
              pad(Text('On my way to $name', style: TextStyle(color: Palette.header, fontSize: 16, fontWeight: FontWeight.bold))),
              const SizedBox(height: 4),
              pad(Text('Who should know? They’ll see you precisely until you arrive or stop.', style: TextStyle(color: Palette.muted, fontSize: 12))),
              const SizedBox(height: 8),
              _ticks('trip', to, () => set(() {})),
              const SizedBox(height: 8),
              pad(FilledButton(
                onPressed: to.isEmpty
                    ? null
                    : () async {
                        Navigator.pop(ctx);
                        // A trip shares precisely until arrival: it needs the location.
                        if (!await _locationFirst()) return;
                        if (!mounted) return;
                        final open = await askTripRules(context, src, dest, to);
                        if (open == null) return;
                        await run('map_start_trip', {'dest': dest, 'to': to.toList(), if (open) 'open': true});
                      },
                child: const Text('Start'),
              )),
            ]),
          ),
        );
      }),
    );
  }

  @override
  void places() {
    showModalBottomSheet<void>(
      context: context,
      isScrollControlled: true,
      builder: (ctx) => FutureBuilder(
        future: src.call('map_visits', {'limit': 20}),
        builder: (ctx, snap) {
          final places = ((view['places'] as List?) ?? []).cast<Json>();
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
                    title: Text(p['said'] as String, style: TextStyle(color: Palette.header)),
                    onTap: () {
                      Navigator.pop(ctx);
                      stage.go((p['lat'] as num).toDouble(), (p['lon'] as num).toDouble());
                    },
                    trailing: Row(mainAxisSize: MainAxisSize.min, children: [
                      TextButton(
                        onPressed: () {
                          Navigator.pop(ctx);
                          trip({'kind': 'place', 'name': p['name'], 'lat': p['lat'], 'lon': p['lon']}, p['said'] as String, {});
                        },
                        child: const Text('On my way'),
                      ),
                      IconButton(
                        tooltip: 'Remove',
                        icon: const Icon(Icons.close, size: 18),
                        onPressed: () {
                          Navigator.pop(ctx);
                          run('map_remove_place', {'id': p['id']});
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
                    run('map_clear_visits');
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

  @override
  void footprint() {
    final f = (view['footprint'] as Json?) ?? {};
    final e = f['around_explored'] as int?, t = f['around_total'] as int?;
    showModalBottomSheet<void>(
      context: context,
      builder: (ctx) => StatefulBuilder(builder: (ctx, set) => SafeArea(
        child: SingleChildScrollView(
          padding: const EdgeInsets.all(16),
          child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
            Text('Footprint', style: TextStyle(color: Palette.header, fontSize: 16, fontWeight: FontWeight.bold)),
            Text('The streets you’ve been to, kept on this phone only. Never sent.', style: TextStyle(color: Palette.muted, fontSize: 12)),
            SwitchListTile(
              contentPadding: EdgeInsets.zero,
              title: Text(Pure.mapWord('footprint_show'), style: TextStyle(color: Palette.text, fontSize: 14)),
              value: fog,
              onChanged: (on) {
                setState(() => fog = on);
                set(() {});
                if (on) _loadFog();
              },
            ),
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
                  run('map_clear_footprint');
                },
                child: const Text('Clear footprint'),
              ),
            ]),
          ]),
        ),
      )),
    );
  }
}
