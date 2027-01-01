// Shake to open the debug log (docs/design/debug-log.md, Shake to open), as
// Discord's mobile app opens its bug report. The phone says when it's
// shaken, on the signal_guilds/shake channel: Android from its
// accelerometer, only while the app is in front and this is on
// (Shake.kt), iOS from its own shake gesture (ShakeWindow in
// AppDelegate.swift). Then Debug log opens, wherever the app is, before
// linking too, unless now is a bad moment ([ShakeToOpen.whyNot]). Nothing
// leaves the phone: sharing or sending the log still takes the person's
// tap, as from Settings.

import 'dart:async';
import 'dart:convert';
import 'dart:io';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'app_lock.dart';
import 'calls.dart';
import 'debug_log.dart';
import 'pure.dart';
import 'store.dart';

/// The open account (or the demo), as a shake needs it: Home's, while it's up.
class ShakeAccount {
  const ShakeAccount({required this.open, required this.calls});

  factory ShakeAccount.of(GuildStore store) =>
      ShakeAccount(open: (context, off) => showAccountDebugLog(context, store, shakeOff: off), calls: store.calls);

  /// Debug log as Settings opens it, saying a shake did ([off] turns it off).
  final Future<void> Function(BuildContext context, VoidCallback off) open;

  /// No shake opens anything during a call.
  final CallController calls;
}

class ShakeToOpen extends ChangeNotifier with WidgetsBindingObserver {
  ShakeToOpen({this.channel = const MethodChannel('signal_guilds/shake')});

  static final instance = ShakeToOpen();

  final MethodChannel channel;

  /// The setting: on unless turned off. It belongs to this phone, kept in
  /// shake.json beside the app's data, as the theme is (appearance.dart):
  /// read before linking, when there's no account to keep it in.
  bool get on => _on;
  bool _on = true;

  /// Whether this phone can tell: Android says false with no
  /// accelerometer. iOS always can.
  bool get available => _available;
  bool _available = true;

  File? _file;
  GlobalKey<NavigatorState>? _navigator;
  ShakeAccount? _account;

  /// The app navigator's routes, to see a dialog or sheet on top
  /// (main.dart gives it to the navigator).
  final routes = ShakeRoutes();

  /// Reads the setting from [file] (null: kept in memory only), and opens
  /// Debug log on [navigator] when shaken.
  void start(File? file, GlobalKey<NavigatorState> navigator) {
    _file = file;
    _navigator = navigator;
    _on = true;
    try {
      final v = jsonDecode(file!.readAsStringSync());
      if (v is Map && v['on'] is bool) _on = v['on'] as bool;
    } catch (_) {}
    channel.setMethodCallHandler(_handle);
    WidgetsBinding.instance.removeObserver(this);
    WidgetsBinding.instance.addObserver(this);
    _tell();
  }

  /// Over every screen of the app, while there is one.
  OverlayState? get overlay => _navigator?.currentState?.overlay;

  /// Stops listening (tests).
  void stop() {
    channel.setMethodCallHandler(null);
    WidgetsBinding.instance.removeObserver(this);
  }

  /// Turns it on or off: saved, and the phone told (Android's sensor
  /// stops when it's off).
  void set(bool on) {
    _on = on;
    final f = _file;
    if (f != null) {
      try {
        f.parent.createSync(recursive: true);
        f.writeAsStringSync(jsonEncode({'on': on}));
      } catch (e) {
        debugPrint("couldn't save the shake setting: $e");
      }
    }
    notifyListeners();
    _tell();
  }

  /// Home, with an account open: Debug log is that account's, and calls
  /// count. Until then (or after [leave]) it's the start screen's.
  void enter(ShakeAccount account) => _account = account;

  void leave(ShakeAccount account) {
    if (identical(_account, account)) _account = null;
  }

  Future<void> Function()? _claim;

  /// While the friend map is open a shake is a bump there
  /// (map_play/meeting.dart), whether or not it would otherwise open Debug
  /// log; [release] gives it back.
  void claim(Future<void> Function() bump) {
    _claim = bump;
    _tell();
  }

  void release(Future<void> Function() bump) {
    if (_claim != bump) return;
    _claim = null;
    _tell();
  }

  // Android's activity can be made again while Dart runs on (Native.kt's
  // engine is the process's), and starts not listening: say it again.
  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.resumed) _tell();
  }

  Future<void> _tell() async {
    try {
      final ok = await channel.invokeMethod<bool>('listen', {'on': _on || _claim != null});
      if (ok != null && ok != _available) {
        _available = ok;
        notifyListeners();
      }
    } on MissingPluginException {
      // No activity yet (Android, started in the background): it asks
      // again when the app comes to the front.
    } on PlatformException {
      // As above.
    }
  }

  // Answered at once: the phone needn't wait while Debug log is open.
  Future<dynamic> _handle(MethodCall call) async {
    if (call.method == 'shake') unawaited(shaken());
  }

  /// Why a shake opens nothing now, or null: it opens Debug log.
  /// - "off": the setting is off.
  /// - "open": Debug log is already open.
  /// - "starting": no screen yet.
  /// - "call": a call is on, ringing, or its screen still up: the phone
  ///   moves at an ear or in a waving hand, and the call's buttons must
  ///   stay in reach. That's our only camera and screen sharing too.
  /// - "locked": App lock is over the app (app_lock.dart).
  /// - "dialog": a dialog, sheet or menu is waiting for an answer.
  /// - "typing": a text box has the keyboard up (on iPhone a shake there
  ///   is iOS's Undo). Focus alone isn't typing: Android's Back hides the
  ///   keyboard and leaves the box focused.
  /// The phone itself sends nothing when the app isn't in front, or (iOS)
  /// with a system screen over it (a share sheet, a picker, Signal's spam
  /// check), or (Android) when the window has lost focus to a system
  /// dialog or the notification shade.
  String? whyNot() {
    if (!_on) return 'off';
    if (AppLock.instance.locked) return 'locked';
    if (debugLogOpen) return 'open';
    if (_navigator?.currentState == null) return 'starting';
    final busy = _busy();
    if (busy == 'call') return busy;
    if (routes.top is PopupRoute) return 'dialog';
    return busy;
  }

  String? _busy() {
    final calls = _account?.calls;
    if (calls != null && (calls.showing || calls.groupRing != null)) return 'call';
    final focus = FocusManager.instance.primaryFocus?.context;
    final keyboard = (WidgetsBinding.instance.platformDispatcher.implicitView?.viewInsets.bottom ?? 0) > 0;
    if (keyboard && focus != null && focus.findAncestorStateOfType<EditableTextState>() != null) return 'typing';
    return null;
  }

  /// The phone was shaken: Debug log, unless [whyNot] says otherwise.
  Future<void> shaken() async {
    // The map it would bump on is behind the lock.
    if (AppLock.instance.locked) return NativeLog.log(3, 'shake', 'shaken: not now (locked)');
    if (_claim case final bump?) {
      // Not with the phone at an ear, nor over iOS's shake to undo.
      final why = _busy();
      NativeLog.log(3, 'shake', why == null ? 'shaken on the map: a bump' : 'shaken on the map: not now ($why)');
      if (why == null) await bump();
      return;
    }
    final why = whyNot();
    NativeLog.log(3, 'shake', why == null ? 'shaken: opening the debug log' : 'shaken: not now ($why)');
    if (why != null) return;
    final context = _navigator!.currentContext!;
    void off() => set(false);
    final account = _account;
    if (account != null) {
      await account.open(context, off);
    } else {
      await showDebugLog(context, backend: notLinked, shakeOff: off);
    }
  }
}

/// The app navigator's routes, the top one last.
class ShakeRoutes extends NavigatorObserver {
  final _routes = <Route<dynamic>>[];

  Route<dynamic>? get top => _routes.lastOrNull;

  @override
  void didPush(Route<dynamic> route, Route<dynamic>? previousRoute) => _routes.add(route);

  @override
  void didPop(Route<dynamic> route, Route<dynamic>? previousRoute) => _routes.remove(route);

  @override
  void didRemove(Route<dynamic> route, Route<dynamic>? previousRoute) => _routes.remove(route);

  @override
  void didReplace({Route<dynamic>? newRoute, Route<dynamic>? oldRoute}) {
    final i = oldRoute == null ? -1 : _routes.indexOf(oldRoute);
    if (newRoute == null) {
      if (i >= 0) _routes.removeAt(i);
    } else if (i >= 0) {
      _routes[i] = newRoute;
    } else {
      _routes.add(newRoute);
    }
  }
}

/// Settings → Shake to open debug log (home.dart's settings sheet, under
/// Debug log).
class ShakeTile extends StatelessWidget {
  const ShakeTile({super.key, this.shake});

  /// The app's, unless a test gives its own.
  final ShakeToOpen? shake;

  @override
  Widget build(BuildContext context) {
    final s = shake ?? ShakeToOpen.instance;
    return ListenableBuilder(
      listenable: s,
      builder: (context, _) => SwitchListTile(
        secondary: const Icon(Icons.vibration_rounded),
        title: Text(Pure.settingsTitle('shake')),
        subtitle: Text(s.available ? Pure.settingsNote('shake') : Pure.settingsWords['no_sensor'] as String),
        value: s.on && s.available,
        onChanged: s.available ? s.set : null,
      ),
    );
  }
}
