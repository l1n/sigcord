// The home screen's widgets (Android's MapWidgets.kt, iOS's MapWidget
// extension; docs/design/friend-map.md, On the home screen). A widget can't
// run us, so we leave it a copy of what core says it shows
// (friend_map/widget.rs) whenever that changed, while we're awake for
// something else. Only while a widget is there: with none, nothing is kept.

import 'dart:async';
import 'dart:convert';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'app_lock.dart';
import 'fit_title.dart';
import 'friend_map.dart' show FriendMapHub, showFriendMap;
import 'main.dart' show appNavigator;
import 'map_host.dart';
import 'map_looks.dart' show MapLooks;
import 'native.dart' show NativeError;
import 'pure.dart';
import 'store.dart';
import 'theme.dart';

class MapWidgets {
  static const ch = MethodChannel('signal_guilds/widgets');
  static Timer? _poll;
  static AppLifecycleListener? _life;
  static StreamSubscription<Json>? _events;
  static VoidCallback? _lock;
  static String _last = '';
  static bool _busy = false;
  static MapSource? _src;

  /// The palette chosen for the map: the small ones follow it.
  static String get _colours => _src == null ? '' : MapLooks.of(_src!).chosen;

  /// Pictures by place and look: a new one only once a friend has moved
  /// about 100 m.
  static final _maps = <String, Uint8List>{};

  static Future<T?> _call<T>(String method, [Object? args]) async {
    try {
      return await ch.invokeMethod<T>(method, args);
    } on MissingPluginException {
      return null; // tests
    }
  }

  /// {count, acis: whose, empty: nothing left for them yet (iOS), locked,
  /// add: can we offer to put one there, none: this build has none (iOS)}.
  static Future<Json> state() async {
    final s = (await _call<Map>('state'))?.cast<String, dynamic>() ?? const <String, dynamic>{};
    none = s['none'] == true;
    return s;
  }

  /// This build has no widgets: the map's settings don't offer them.
  static bool none = false;

  static Future<void> add(String kind) => _call('add', {'kind': kind});
  static Future<void> setLocked(bool on) => _call('locked', {'on': on});

  static void start(GuildStore store, MapSource src) {
    _poll?.cancel();
    _events?.cancel();
    _life?.dispose();
    _last = '';
    _src = src;
    _lock?.call();
    // Turned on or off: the widgets empty, or fill again, at once.
    var on = AppLock.instance.on;
    void changed() {
      if (on != AppLock.instance.on) refresh(store);
      on = AppLock.instance.on;
    }

    AppLock.instance.addListener(changed);
    _lock = () => AppLock.instance.removeListener(changed);
    ch.setMethodCallHandler((call) async {
      final a = (call.arguments as Map?)?.cast<String, dynamic>() ?? const {};
      if (call.method == 'open') AppLock.instance.whenOpen(() => _open(store, a['aci'] as String? ?? ''));
      if (call.method == 'buzz' && !AppLock.instance.lockedNow()) await _buzz(src, a);
      if (call.method == 'refresh') await refresh(store);
    });
    // What was pressed before we were listening.
    _call('ready');
    refresh(store);
    _poll = Timer.periodic(const Duration(seconds: 60), (_) => refresh(store));
    _events = src.events.listen((_) => refresh(store));
    // iOS doesn't tell us of a widget put there meanwhile.
    _life = AppLifecycleListener(onHide: () => refresh(store), onResume: () => refresh(store));
  }

  /// The account can't be opened (shut.dart): Buzz says [words].
  static void shut(String words) {
    ch.setMethodCallHandler((call) async {
      final a = (call.arguments as Map?) ?? const {};
      if (call.method == 'buzz') await _call('buzzed', {'aci': a['aci'], 'n': a['n'], 'text': words});
    });
    _call('ready');
  }

  static Future<void> stop() async {
    _poll?.cancel();
    _events?.cancel();
    _life?.dispose();
    _lock?.call();
    _lock = null;
    _poll = null;
    _events = null;
    _life = null;
    _last = '';
    _maps.clear();
    _src = null;
    await _call('clear');
  }

  /// The map, on a friend's card; without them (they've stopped sharing) or
  /// with the map off, just the map, which says so itself.
  static void _open(GuildStore store, String aci) {
    if (FriendMapHub.goTo case final goTo?) return goTo({'aci': aci}, false);
    final nav = appNavigator.currentState;
    if (nav != null) showFriendMap(nav.context, store, at: aci);
  }

  static Future<void> _buzz(MapSource src, Json a) async {
    String said;
    try {
      said = await src.call('map_buzz', {'aci': a['aci']}) as String;
    } on NativeError catch (e) {
      said = e.message;
    } catch (_) {
      said = '';
    }
    await _call('buzzed', {'aci': a['aci'], 'n': a['n'], 'text': said});
  }

  static Future<void> refresh(GuildStore store) async {
    if (_busy) return;
    _busy = true;
    try {
      final s = await state();
      if ((s['count'] as int? ?? 0) == 0) {
        if (_last.isNotEmpty) await _call('clear');
        _last = '';
        return;
      }
      final Json w = _shown(await store.guild.call('map_widget') as Json);
      final friends = (w['friends'] as List).cast<Json>();
      // Faces without a photo keep their colour from the app.
      final own = [for (final f in friends) {...f, 'color': avatarColor(f['aci'] as String).toARGB32()}];
      final json = jsonEncode({...w, 'friends': own, 'demo': store.demo});
      // One with nothing yet gets the words at once: the pictures take a
      // while, and the app may be put away before they're drawn.
      if (s['empty'] == true) await _call('put', {'json': json, 'faces': const <String, Uint8List>{}, 'maps': const <String, Map<String, Uint8List>>{}});
      // Whose map is wanted: theirs, else the first few.
      final asked = ((s['acis'] as List?) ?? const []).cast<String>().where((a) => a.isNotEmpty).toSet();
      final faces = <String, Uint8List>{}, maps = <String, Map<String, Uint8List>>{};
      var drawn = 0;
      // Android knows whom each widget is for; iOS doesn't say.
      final few = s['maps'] as int? ?? 1;
      for (final f in friends) {
        final aci = f['aci'] as String;
        final face = await store.avatarOf(aci);
        if (face != null) faces[aci] = face;
        if (f['lat'] == null || !(asked.contains(aci) || drawn < few)) continue;
        drawn++;
        final day = await _map(store, f, false), night = await _map(store, f, true);
        if (day != null && night != null) maps[aci] = {'day': day, 'night': night};
      }
      final now = '$json ${faces.length} ${maps.keys.join()} ${maps.values.map((m) => m['day']!.length).join(',')} $_colours $asked';
      if (now == _last) return;
      await _call('put', {'json': json, 'faces': faces, 'maps': maps});
      _last = now;
    } catch (_) {
      // The account closed under us, or the platform refused: next time.
    } finally {
      _busy = false;
    }
  }

  /// With App lock on, no friends on the home screen: a widget is there for
  /// whoever holds the phone, and iOS's can't be told in time when sigcord
  /// locks.
  static Json _shown(Json w) => !AppLock.instance.on
      ? w
      : {...w, 'friends': const <Json>[], 'title': Pure.lockedWords['widget_title'], 'body': Pure.lockedWords['widget_body']};

  static Future<Uint8List?> _map(GuildStore store, Json f, bool dark) async {
    double near(Object? v) => ((v as num) * 1000).round() / 1000;
    final lat = near(f['lat']), lon = near(f['lon']);
    final key = '$lat $lon ${f['zoom']} $dark $_colours';
    final had = _maps[key];
    if (had != null) return had;
    final b = await store.guild.callApart('map_picture',
        {'lat': lat, 'lon': lon, 'zoom': f['zoom'], 'width': 600, 'height': 400, 'scale': 2.0, 'dark': dark}) as String?;
    if (b == null) return null;
    if (_maps.length > 16) _maps.remove(_maps.keys.first);
    return _maps[key] = base64Decode(b);
  }
}

/// Adding widgets, and what they show where the phone is locked.
class WidgetsScreen extends StatefulWidget {
  const WidgetsScreen({super.key, required this.source});
  final MapSource source;
  @override
  State<WidgetsScreen> createState() => _WidgetsScreenState();
}

class _WidgetsScreenState extends State<WidgetsScreen> {
  Json? words;
  Json state = const {};

  @override
  void initState() {
    super.initState();
    _reload();
  }

  Future<void> _reload() async {
    final w = await widget.source.call('map_widget').catchError((_) => null) as Json?;
    final s = await MapWidgets.state();
    if (w != null && mounted) {
      setState(() {
        words = w['words'] as Json;
        state = s;
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    final w = words;
    if (w == null) return Scaffold(appBar: AppBar(), body: const Center(child: CircularProgressIndicator()));
    Widget kind(IconData icon, String title, String about, String kind) => ListTile(
          leading: Icon(icon, color: Palette.header),
          title: Text(title, style: TextStyle(color: Palette.text)),
          // The button below, not beside: large text needs the whole width.
          subtitle: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
            Text(about, style: TextStyle(color: Palette.muted)),
            if (state['add'] == true)
              Padding(
                padding: const EdgeInsets.only(top: 8, bottom: 4),
                child: FilledButton(onPressed: () => MapWidgets.add(kind), child: Text(w['add'] as String)),
              ),
          ]),
        );
    return Scaffold(
      appBar: AppBar(title: FitTitle(w['settings'] as String)),
      body: ListView(children: [
        Padding(padding: const EdgeInsets.all(16), child: Text(w['intro'] as String, style: TextStyle(color: Palette.muted))),
        kind(Icons.person_pin_circle_outlined, w['one'] as String, w['one_about'] as String, 'one'),
        kind(Icons.people_outline, w['several'] as String, w['several_about'] as String, 'several'),
        if (state['add'] != true)
          Padding(padding: const EdgeInsets.all(16), child: Text(w['add_ios'] as String, style: TextStyle(color: Palette.text))),
        SwitchListTile(
          title: Text(w['on_locked'] as String, style: TextStyle(color: Palette.text)),
          subtitle: Text(w['on_locked_about'] as String, style: TextStyle(color: Palette.muted)),
          value: state['locked'] == true,
          onChanged: (on) async {
            await MapWidgets.setLocked(on);
            await _reload();
          },
        ),
      ]),
    );
  }
}
