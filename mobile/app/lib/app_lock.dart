// App lock, hiding sigcord and the incognito keyboard (docs/design/app-lock.md).
// Core decides (guild_core::app_lock, one for the process, asked through
// Pure); the native side (AppLock.kt, AppLock.swift) tells it when the app
// goes and comes, raises the phone's own check, and keeps the app's picture
// out of the app switcher. Here is Dart's part: the lock over the app
// (app_lock_view.dart), what waits until it's open, and the app's own word
// that it's in front, which it isn't while locked.

import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter/services.dart';

import 'pure.dart';
import 'store.dart';

class AppLock extends ChangeNotifier with WidgetsBindingObserver {
  AppLock({this.channel = const MethodChannel('signal_guilds/app_lock'), this.opens = Pure.appLockStart, this.answers = Pure.appLock});

  static final instance = AppLock();

  final MethodChannel channel;

  /// How core opens it, and answers what happened; a test may give its own.
  final Json Function(String? dir, {required String os, int sdk, bool missed, bool fresh}) opens;
  final Json Function(Json what, {int? now}) answers;

  /// How it stands (core's View).
  Json view = const {};

  /// Nothing of the app shows but the lock.
  bool get locked => view['locked'] == true;

  /// App lock is on.
  bool get on => view['on'] == true;

  /// The account, once it's open: the lock screen shows its calls, and the
  /// native side doesn't raise the check over one's buttons.
  final account = ValueNotifier<GuildStore?>(null);
  GuildStore? _of;
  bool _inCall = false;

  void _onAccount() {
    _of?.calls.removeListener(_onCall);
    _of = account.value;
    _of?.calls.addListener(_onCall);
  }

  void _onCall() {
    final now = _of?.lockCall.screen != null;
    if (now == _inCall) return;
    _inCall = now;
    unawaited(_native('call', {'on': now}));
    if (now && locked) tell(const {'do': 'call'});
  }

  /// Says something from core, once ("this phone has no lock any more").
  void Function(String text)? onSay;

  final _onceOpen = <VoidCallback>[];
  final _waiting = <int, VoidCallback>{};
  Timer? _again;
  bool _drawing = false;

  /// Before the first frame, so a locked app never draws another. The
  /// native side has opened it by now; the arguments are for tests, and a
  /// phone whose native side couldn't. First among the binding's
  /// observers, so Back is ours while locked, not the navigator's.
  void start(String? dir, {bool fresh = false, int sdk = 0}) {
    _again?.cancel();
    _onceOpen.clear();
    _waiting.clear();
    _colour = null;
    view = const {};
    WidgetsBinding.instance
      ..removeObserver(this)
      ..addObserver(this);
    account
      ..removeListener(_onAccount)
      ..addListener(_onAccount);
    channel.setMethodCallHandler(_heard);
    _refused = _missed = false;
    _open = () => opens(dir, os: defaultTargetPlatform == TargetPlatform.iOS ? 'ios' : 'android', sdk: sdk, missed: _missed, fresh: fresh);
    _take(_opened());
  }

  late Json Function() _open;

  /// Core gave no answer when it was last asked: to open it, or ([_missed])
  /// to something that happened with App lock on, here or on the native
  /// side. That may have been that the app was left, and core still think
  /// it's open: it's locked before core's word counts again.
  bool _refused = false;
  bool _missed = false;

  /// How it counts then: locked, as it may be on. (Settings that can't be
  /// read don't refuse it: core locks it then, and says so.)
  static Json get _shut => {'on': true, 'locked': true, 'screen': _shutWords()};

  /// Its words are core's, which may answer this though it gave no answer
  /// about the lock.
  // Not translated: what's here is for when core can't be reached at all.
  static Json _shutWords() {
    try {
      return {'title': Pure.start('locked'), 'line': Pure.start('lock_silent'), 'button': Pure.start('try_again')};
    } catch (_) {
      return const {
        'title': 'sigcord is locked',
        'line': 'App lock isn’t answering, so sigcord stays locked. Try again, or close sigcord and open it again.',
        'button': 'Try again',
      };
    }
  }

  Json _opened() {
    try {
      final v = _open();
      _refused = _missed = false;
      return v;
    } catch (e) {
      debugPrint('App lock couldn’t be started: $e');
      _refused = true;
      return _shut;
    }
  }

  /// What core answers to [what]; refused before, it's asked to open it
  /// first. No answer counts as locked, with App lock on. With it off all
  /// stays as it was: nobody's locked out by a fault that isn't about them.
  Json _ask(Json what, {int? now}) {
    var last = view;
    if (_refused) {
      last = _opened();
      if (_refused) return last;
    }
    try {
      return answers(what, now: now);
    } catch (e) {
      debugPrint('App lock got no answer: $e');
      // (But for what's said once.)
      if (last['on'] != true) return {...last}..removeWhere((k, _) => const {'open', 'say', 'wait'}.contains(k));
      _refused = _missed = true;
      return _shut;
    }
  }

  /// [what] happened here, or is wanted here: core says what follows, and
  /// the native side does its part of it.
  void tell(Json what, {int? now}) {
    _take(_ask(what, now: now));
    unawaited(_native('follow'));
  }

  /// Something changed on the native side: its answer has what core says
  /// once (what opens, what to tell); how it stands is asked again, as ours
  /// may have changed it since. Or that core gave it no answer.
  Future<void> _heard(MethodCall call) async {
    if (call.method != 'view') return;
    final said = (jsonDecode(call.arguments as String) as Map).cast<String, dynamic>();
    if (said['missed'] == true) _refused = _missed = true;
    _take({..._ask(const {'do': 'look'}), 'open': said['open'], 'say': said['say']});
  }

  Future<void> _native(String method, [Object? args]) async {
    try {
      await channel.invokeMethod<void>(method, args);
    } on MissingPluginException {
      // Tests.
    }
  }

  void _take(Json v) {
    final was = locked;
    view = v;
    _again?.cancel();
    // The phone's own timer counts its sleep too (AppLock.kt); this one is
    // for iOS while it lets us run.
    final locksIn = v['locks_in'] as int?;
    _again = locksIn == null ? null : Timer(Duration(milliseconds: locksIn + 20), () => tell(const {'do': 'look'}));
    if (locked) {
      LockedLifecycle.hold(true);
      _sayDrawn();
    }
    _sayBack();
    notifyListeners();
    if (was && !locked) {
      // What was asked for goes first: the chat that was open isn't seen
      // (nor read) on the way to it.
      final once = [..._onceOpen];
      _onceOpen.clear();
      for (final f in once) {
        f();
      }
    }
    if (v['open'] case final int n) {
      final open = _waiting.remove(n);
      _waiting.clear();
      open?.call();
    }
    if (!locked) LockedLifecycle.hold(false);
    if (v['say'] case final String text) onSay?.call(text);
  }

  /// [open] goes to something asked for from outside (a notification's
  /// chat, a link, a share): now, or once after unlocking. Only the newest
  /// waits.
  void whenOpen(VoidCallback open) {
    if (!lockedNow()) return open();
    final v = _ask(const {'do': 'arrive'});
    if (v['wait'] case final int n) {
      _waiting
        ..clear()
        ..[n] = open;
    } else if (_refused) {
      _onceOpen.add(open);
    } else {
      _take(v);
      open();
    }
  }

  /// [f] once the app is open, for what the app itself puts off (its home
  /// screen, at a start).
  void onceOpen(VoidCallback f) => locked ? _onceOpen.add(f) : f();

  /// Done once the app is open; now, if it is. For what was pressed in it
  /// and ends in a window of the phone's or another app's (a file that had
  /// to be fetched first): that would come over the lock.
  Future<void> untilOpen() {
    if (!lockedNow()) return Future.value();
    final opened = Completer<void>();
    _onceOpen.add(opened.complete);
    return opened.future;
  }

  /// Whether it's locked at this moment, not at the last look: before
  /// saying something the lock would leave out. Asked while widgets are
  /// built too (the home screen's first share), where nobody may be told:
  /// they hear right after.
  bool lockedNow() {
    if (!on || locked) return locked;
    final v = _ask(const {'do': 'look'});
    if (v['locked'] != true && v['say'] == null) return false;
    if (SchedulerBinding.instance.schedulerPhase == SchedulerPhase.persistentCallbacks) {
      scheduleMicrotask(() => _take(v));
    } else {
      _take(v);
    }
    return v['locked'] == true;
  }

  /// The native cover over a returning app (its last picture is a chat's)
  /// may go once the lock is on the glass. Flutter works on two frames at a
  /// time at most, so when a third is built the first has been drawn.
  void _sayDrawn([int frames = 3]) {
    if (frames == 3 && _drawing) return;
    _drawing = true;
    WidgetsBinding.instance
      ..addPostFrameCallback((_) {
        if (locked && frames > 1) return _sayDrawn(frames - 1);
        _drawing = false;
        if (locked) unawaited(_native('drawn'));
      })
      ..scheduleFrame();
  }

  /// What the native covers are painted in: the lock's colour, as the
  /// app's theme has it.
  void paint(Color to) {
    final colour = to.toARGB32();
    if (colour == _colour) return;
    _colour = colour;
    unawaited(_native('colour', {'colour': colour}));
  }

  int? _colour;

  /// Back leaves a locked app, instead of moving about in it (Android 12
  /// and older; [navigation] has the gesture).
  @override
  Future<bool> didPopRoute() async {
    if (!locked) return false;
    unawaited(_native('away'));
    return true;
  }

  /// Whether the navigator has anywhere to go back to (MaterialApp's
  /// onNavigationNotification). While locked Android is told it hasn't, so
  /// its back gesture leaves the app too, and moves nothing in it.
  bool navigation(NavigationNotification n) {
    _goesBack = n.canHandlePop;
    _sayBack();
    return true;
  }

  bool _goesBack = false;
  bool? _saidBack;
  void _sayBack() {
    final to = _goesBack && !locked;
    if (to == _saidBack) return;
    _saidBack = to;
    unawaited(SystemNavigator.setFrameworkHandlesBack(to));
  }
}

/// While sigcord is locked it isn't in front, whatever the phone says: the
/// open chat isn't read (no read receipts), messages notify, stories,
/// videos and presence wait. Every part of the app asks the lifecycle, so
/// it's said there, once. The lock itself still draws: Flutter draws while
/// "inactive".
mixin LockedLifecycle on WidgetsBinding {
  AppLifecycleState? _real;
  bool _held = false;

  // _pass calls super's, unless it has been told that already.
  @override
  // ignore: must_call_super
  void handleAppLifecycleStateChanged(AppLifecycleState state) {
    _real = state;
    _pass(_held && state == AppLifecycleState.resumed ? AppLifecycleState.inactive : state);
  }

  void _pass(AppLifecycleState state) {
    if (state != lifecycleState) super.handleAppLifecycleStateChanged(state);
  }

  static void hold(bool on) {
    final b = WidgetsBinding.instance;
    if (b is! LockedLifecycle || b._held == on) return;
    b._held = on;
    if (on) {
      // None yet counts as in front, everywhere.
      if (b.lifecycleState == null || b.lifecycleState == AppLifecycleState.resumed) b._pass(AppLifecycleState.inactive);
    } else if (b._real == null || b._real == AppLifecycleState.resumed) {
      b._pass(AppLifecycleState.resumed);
    }
  }
}

/// Asks the keyboard not to learn, for every text field there is or will
/// be: Flutter tells the phone about a field in one place, and it's put in
/// there (Android's IME_FLAG_NO_PERSONALIZED_LEARNING; iOS has no such
/// thing). While [incognito] says so.
class IncognitoMessenger extends BinaryMessenger {
  IncognitoMessenger(this._to, this.incognito);
  final BinaryMessenger _to;
  final bool Function() incognito;

  @override
  Future<ByteData?>? send(String channel, ByteData? message) =>
      _to.send(channel, channel == SystemChannels.textInput.name && message != null && incognito() ? unlearned(message) : message);

  @override
  void setMessageHandler(String channel, MessageHandler? handler) => _to.setMessageHandler(channel, handler);

  @override
  // ignore: deprecated_member_use (part of BinaryMessenger still)
  Future<void> handlePlatformMessage(String channel, ByteData? data, PlatformMessageResponseCallback? callback) =>
      // ignore: deprecated_member_use
      _to.handlePlatformMessage(channel, data, callback);

  /// The same message, with a field's configuration (and those of the form
  /// it's in) asking for no learning.
  @visibleForTesting
  static ByteData unlearned(ByteData message) {
    const codec = JSONMethodCodec();
    final call = codec.decodeMethodCall(message);
    final Object? args = switch ((call.method, call.arguments)) {
      ('TextInput.setClient', [final id, final Map config]) => [id, _quiet(config)],
      ('TextInput.updateConfig', final Map config) => _quiet(config),
      _ => null,
    };
    return args == null ? message : codec.encodeMethodCall(MethodCall(call.method, args));
  }

  static Map<String, dynamic> _quiet(Map config) => {
        ...config.cast<String, dynamic>(),
        'enableIMEPersonalizedLearning': false,
        if (config['fields'] case final List fields) 'fields': [for (final f in fields) f is Map ? _quiet(f) : f],
      };
}

/// The app's binding: Flutter's own, with the two above.
class SigcordBinding extends WidgetsFlutterBinding with LockedLifecycle {
  /// Unless there's one already (the on-device tests').
  static void ensureInitialized() {
    try {
      WidgetsBinding.instance;
    } on Error {
      SigcordBinding();
    }
  }

  @override
  BinaryMessenger createBinaryMessenger() =>
      IncognitoMessenger(super.createBinaryMessenger(), () => defaultTargetPlatform == TargetPlatform.android && AppLock.instance.view['incognito'] == true);
}
