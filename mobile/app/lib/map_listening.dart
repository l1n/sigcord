// What friends are listening to (core's friend_map/listening.rs): whom ours
// goes to, and on Android what's playing, from NowPlaying.kt. It's read
// only while someone is picked and Android's notification access is given,
// which is explained before it's asked for. iPhones only show friends'.

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'fit_title.dart';
import 'map_extras.dart';
import 'map_host.dart';
import 'store.dart';
import 'theme.dart';

/// "signal_guilds/listening": Android's media sessions.
class NowPlaying {
  static const ch = MethodChannel('signal_guilds/listening');
  static Timer? _poll;
  static bool _watching = false;

  /// Null: this phone can't.
  static Future<bool?> allowed() async {
    try {
      return await ch.invokeMethod<bool>('allowed');
    } on MissingPluginException {
      return null;
    }
  }

  static Future<void> settings() async {
    try {
      await ch.invokeMethod('settings');
    } on MissingPluginException {
      // iOS, tests
    }
  }

  static Future<void> _watch(bool on) async {
    if (on == _watching) return;
    try {
      _watching = (await ch.invokeMethod<bool>('watch', {'on': on}) ?? false) && on;
    } on MissingPluginException {
      _watching = false;
    }
  }

  static void start(MapSource src) {
    _poll?.cancel();
    ch.setMethodCallHandler((call) async {
      if (call.method == 'playing') {
        final p = (call.arguments as Map?)?.cast<String, dynamic>();
        await src.call('map_playing', {'playing': p}).catchError((_) => null);
      }
    });
    Future<void> look() async {
      final want = await src.call('map_listening_wanted').catchError((_) => false);
      await _watch(want == true);
    }

    look();
    // Runs only while the phone is awake anyway: it wakes nothing.
    _poll = Timer.periodic(const Duration(seconds: 10), (_) => look());
  }

  static void stop() {
    _poll?.cancel();
    _poll = null;
    _watch(false);
  }
}

class ListeningScreen extends StatefulWidget {
  const ListeningScreen({super.key, required this.source, this.open = ''});
  final MapSource source;

  /// "map-listening-ask": the permission's explanation, for a screenshot.
  final String open;
  @override
  State<ListeningScreen> createState() => _ListeningScreenState();
}

class _ListeningScreenState extends State<ListeningScreen> with WidgetsBindingObserver {
  Json? view;

  /// Notification access; null on a phone that can't.
  bool? allowed;
  Timer? _tick;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _reload().then((_) {
      if (widget.open == 'map-listening-ask' && mounted) _ask();
    });
    _tick = Timer.periodic(const Duration(seconds: 3), (_) => _reload());
  }

  @override
  void dispose() {
    _tick?.cancel();
    WidgetsBinding.instance.removeObserver(this);
    super.dispose();
  }

  // Back from Android's settings.
  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.resumed) _reload();
  }

  Future<void> _reload() async {
    final v = await widget.source.call('map_listening').catchError((_) => null) as Json?;
    final a = await NowPlaying.allowed();
    if (v != null && mounted) {
      setState(() {
        view = v;
        allowed = a;
      });
    }
  }

  /// Whether to go on to Android's settings.
  Future<bool> _ask() async {
    final ask = view!['ask'] as Json;
    final go = await showDialog<bool>(
      context: context,
      builder: (ctx) => AlertDialog(
        title: Text(ask['title'] as String),
        scrollable: true,
        content: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
          for (final p in (ask['body'] as List).cast<String>()) Padding(padding: const EdgeInsets.only(bottom: 10), child: Text(p)),
        ]),
        actions: [
          TextButton(onPressed: () => Navigator.pop(ctx, false), child: Text(ask['not_now'] as String)),
          FilledButton(onPressed: () => Navigator.pop(ctx, true), child: Text(ask['go'] as String)),
        ],
      ),
    );
    if (go == true) await NowPlaying.settings();
    return go == true;
  }

  Future<void> _set(Json r, bool on) async {
    if (on && allowed == false && !await _ask()) return;
    await widget.source.call('map_listen_with', {'aci': r['aci'], 'on': on}).catchError((_) => null);
    await _reload();
  }

  @override
  Widget build(BuildContext context) {
    final v = view;
    if (v == null) return Scaffold(appBar: AppBar(), body: const Center(child: CircularProgressIndicator()));
    final rows = (v['rows'] as List).cast<Json>();
    final ask = v['ask'] as Json;
    final can = allowed != null;
    return Scaffold(
      appBar: AppBar(title: FitTitle(v['title'] as String)),
      body: ListView(children: [
        Padding(padding: const EdgeInsets.all(16), child: Text((can ? v['intro'] : v['cannot']) as String, style: TextStyle(color: Palette.muted))),
        if (allowed == false && rows.any((r) => r['on'] == true))
          ListTile(
            leading: Icon(Icons.warning_amber, color: Palette.warning),
            title: Text(ask['missing'] as String, style: TextStyle(color: Palette.text)),
            trailing: TextButton(onPressed: _ask, child: Text(ask['settings'] as String)),
          ),
        if (can && v['now'] != null)
          ListTile(leading: Icon(Icons.music_note, color: Palette.green), title: Text(v['now'] as String, style: TextStyle(color: Palette.text))),
        if (rows.isEmpty) Padding(padding: const EdgeInsets.all(16), child: Text(v['nobody'] as String, style: TextStyle(color: Palette.faint))),
        for (final r in rows)
          ListTile(
            leading: MapFace(source: widget.source, aci: r['aci'] as String, name: r['name'] as String),
            title: Text(r['name'] as String, style: TextStyle(color: Palette.text)),
            subtitle: switch ([if (can) r['held'], r['line']].whereType<String>().join('\n')) { '' => null, final s => Text(s, style: TextStyle(color: Palette.muted)) },
            trailing: can ? Switch(value: r['on'] == true, onChanged: (on) => _set(r, on)) : null,
          ),
      ]),
    );
  }
}
