// Staying connected while the app is closed (Android; Background.kt), and
// a call's ring as a system incoming-call notification when the app isn't
// in front. Signal's own app is woken by Google's push, which Signal's
// servers send only to Signal's app; so, as Molly-FOSS does, a foreground
// service keeps the connection instead. iOS has no equivalent for apps
// other than Signal's own: there the app gets calls and messages while open.

import 'dart:async';
import 'dart:io' show Platform;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'store.dart';
import 'theme.dart';

Color get _warn => Palette.warning;

class NativeBackground {
  static const ch = MethodChannel('signal_guilds/background');

  static Future<T?> _call<T>(String method, [Object? args]) async {
    try {
      return await ch.invokeMethod<T>(method, args);
    } on MissingPluginException {
      // iOS and tests: nothing native here.
      return null;
    }
  }

  /// {stay, battery_exempt, full_screen}, or null where there's no such thing.
  static Future<Json?> state() async => _heard((await _call<Map>('state'))?.cast<String, dynamic>());
  static Future<Json?> setStay(bool on) async => _heard((await _call<Map>('setStay', {'on': on}))?.cast<String, dynamic>());

  /// Stay connected is on, as last heard (never on iOS).
  static final stays = ValueNotifier(false);
  static Json? _heard(Json? s) {
    if (s != null) stays.value = s['stay'] == true;
    return s;
  }

  /// A linked account opened: stay connected unless the user said not to.
  static Future<void> defaultOn() => _call('defaultOn');

  /// No linked account to open (Android may have started us for one).
  static Future<void> idle() => _call('idle');

  /// Keep the app running while the link screen is open (Android pauses
  /// it otherwise, and Signal then drops the code).
  static Future<void> linking(bool on) => _call('linking', {'on': on});

  /// What's ringing us (null: nothing). Shown only while we're not in front.
  /// [key] names the ring (the call state's `ring_notice`): one
  /// notification for each, changed in place, and it alerts once however
  /// often it's put back; [until] (ms) is when it goes at the latest.
  static Future<void> ring(String? title, {String body = '', String? key, int? until}) => _call(
      'ring',
      title == null
          ? {}
          : {
              'title': title,
              'body': body,
              'key': key ?? title,
              if (until != null) 'until': until,
            });

  /// The call over the lock screen, as JSON from lock_call.dart (null:
  /// none). Shown only while the phone's locked.
  static Future<void> callScreen(String? json) => _call('callScreen', {'screen': json});

  static Future<bool> askBatteryExempt() async => await _call<bool>('askBatteryExempt') ?? false;
  static Future<bool> fullScreenSettings() async => await _call<bool>('fullScreenSettings') ?? false;

  /// Answer or Decline on the ring's notification, or a button pressed
  /// on the call over the lock screen (by its id).
  static void onCallAction(void Function(String action) f) {
    ch.setMethodCallHandler((call) async {
      if (call.method == 'callAction' && call.arguments is String) f(call.arguments as String);
    });
  }
}

/// Settings → Messages and calls while closed.
Future<void> showBackgroundSettings(BuildContext context) =>
    showModalBottomSheet<void>(context: context, builder: (_) => const SafeArea(child: SingleChildScrollView(child: BackgroundSettings())));

class BackgroundSettings extends StatefulWidget {
  const BackgroundSettings({super.key, this.initial});

  /// For tests: the state to show, instead of asking Android.
  final Json? initial;

  @override
  State<BackgroundSettings> createState() => _BackgroundSettingsState();
}

class _BackgroundSettingsState extends State<BackgroundSettings> with WidgetsBindingObserver {
  Json? s;

  @override
  void initState() {
    super.initState();
    s = widget.initial;
    WidgetsBinding.instance.addObserver(this);
    if (s == null) _load();
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    super.dispose();
  }

  // Back from Android's settings: what changed there.
  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.resumed && widget.initial == null) _load();
  }

  Future<void> _load() async {
    final v = await NativeBackground.state();
    if (mounted) setState(() => s = v);
  }

  @override
  Widget build(BuildContext context) {
    final v = s;
    if (v == null) {
      return Padding(
        padding: const EdgeInsets.all(20),
        child: Text(
            Platform.isIOS
                ? 'iOS lets only Signal’s own app wake for calls and messages, so this app gets them while it’s open.'
                : 'Loading…',
            style: TextStyle(color: Palette.muted)),
      );
    }
    final stay = v['stay'] == true;
    return Column(mainAxisSize: MainAxisSize.min, children: [
      SwitchListTile(
        secondary: const Icon(Icons.wifi_tethering_rounded),
        title: const Text('Stay connected'),
        subtitle: const Text('Get messages and calls while the app is closed. A quiet notification shows while it’s on.'),
        value: stay,
        onChanged: (on) async {
          final r = await NativeBackground.setStay(on);
          if (mounted && r != null) setState(() => s = r);
          if (on && r?['battery_exempt'] != true) await NativeBackground.askBatteryExempt();
        },
      ),
      if (stay && v['battery_exempt'] != true)
        ListTile(
          leading: Icon(Icons.battery_alert_rounded, color: _warn),
          title: const Text('Let it run in the background'),
          subtitle: const Text('Android’s battery saving cuts the connection otherwise.'),
          onTap: NativeBackground.askBatteryExempt,
        ),
      if (stay && v['full_screen'] != true)
        ListTile(
          leading: Icon(Icons.ring_volume_rounded, color: _warn),
          title: const Text('Show calls on the lock screen'),
          subtitle: const Text('Android asks you to allow full-screen notifications for calls.'),
          onTap: NativeBackground.fullScreenSettings,
        ),
      const SizedBox(height: 8),
    ]);
  }
}
