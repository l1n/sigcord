// The call screen and a group's ring are up only while there's a call, or
// that ring, behind them (call_route.dart, call_ui.dart). One that rang and
// ended while the app was in the background, where no frame is drawn, once
// left a screen of nobody: "Someone", no words, and an End that did nothing.
// On the app's own home screen and core's demo; what the engine says is the
// test's, and no call is made.
import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart' show defaultTargetPlatform;
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/call_ui.dart';
import 'package:signal_guilds/home.dart' show HomeScreen;
import 'package:signal_guilds/native.dart' show Guild, NativeError;
import 'package:signal_guilds/notify.dart' show NativeNotify;
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/system_bars.dart' show SystemBars;
import 'package:signal_guilds/theme.dart';

import 'core_demo.dart';

/// Core's demo, answered in place, but for its calls: those are the test's.
class _Guild extends Fake implements Guild {
  _Guild(this.core);
  final CoreDemo core;
  final changesOut = StreamController<Json>.broadcast(sync: true);
  final asked = <String>[];

  /// What a method answers instead, or throws.
  final instead = <String, FutureOr<dynamic> Function()>{};

  @override
  Stream<Json> get changes => changesOut.stream;
  @override
  Future<dynamic> call(String method, [Json params = const {}]) async {
    asked.add(method == 'call_decline_ring' ? '$method ${params['ring']}' : method);
    if (instead[method] case final does?) return does();
    if (method.startsWith('call_')) return null;
    try {
      return core.call(method, params);
    } on StateError catch (e) {
      throw NativeError(e.message);
    }
  }

  @override
  Future<dynamic> callApart(String method, [Json params = const {}]) => call(method, params);
  @override
  Future<Uint8List> bytes(String method, [Json params = const {}]) async => core.bytes(method, params);
}

/// Signal groups' ids, as core reads them (32 bytes, base64).
String _gid(int n) => base64Encode(List<int>.filled(32, n));
final _fam = _gid(3), _club = _gid(4);

const _phones = TargetPlatformVariant({TargetPlatform.android, TargetPlatform.iOS});

void main() {
  late CoreDemo core;
  late _Guild guild;
  late GuildStore store;
  late String ada, linus;

  setUp(() {
    core = CoreDemo.start();
    guild = _Guild(core);
    TestWidgetsFlutterBinding.ensureInitialized().defaultBinaryMessenger.setMockMethodCallHandler(NativeNotify.ch, (c) async => null);
  });
  tearDown(() {
    TestWidgetsFlutterBinding.instance.defaultBinaryMessenger.setMockMethodCallHandler(NativeNotify.ch, null);
    core.stop();
  });

  /// The app on its home screen, on the test's clock.
  Future<void> open(WidgetTester tester) async {
    tester.view.physicalSize = const Size(412, 915);
    tester.view.devicePixelRatio = 1;
    tester.view.padding = const FakeViewPadding(top: 24);
    tester.view.viewPadding = const FakeViewPadding(top: 24);
    addTearDown(tester.view.reset);
    // The test font is wider than any phone's.
    tester.platformDispatcher.textScaleFactorTestValue = 0.5;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    store = GuildStore(guild, demo: true);
    store.calls.now = () => tester.binding.clock.now();
    await store.init();
    final people = await store.contacts();
    String aci(String name) => people.firstWhere((c) => c['name'] == name)['aci'] as String;
    (ada, linus) = (aci('Ada'), aci('Linus'));
    await tester.pumpWidget(MaterialApp(
      theme: buildTheme(),
      builder: (context, child) => SystemBars(child: child!),
      home: HomeScreen(store: store),
    ));
    await tester.pump(const Duration(seconds: 1));
  }

  Future<void> close(WidgetTester tester) async {
    await tester.pumpWidget(const SizedBox());
    store.dispose();
    await tester.pump(const Duration(minutes: 1));
  }

  /// What the engine says.
  void say(Json e) => guild.changesOut.add({'type': 'call', ...e});
  void phase(String p, {String call = '9', String reason = 'RemoteHangup'}) =>
      say({'event': 'phase', 'peer': ada, 'call': call, 'phase': p, 'video': false, 'reason': reason});
  void ring(String group, String id, {bool over = false}) =>
      say({'event': 'group_ring', 'group': group, 'ring': id, 'from': linus, 'update': over ? 'cancelled' : 'requested'});
  void group(String g, String phase, {String? reason}) => say({'event': 'group', 'group': g, 'phase': phase, if (reason != null) 'reason': reason});

  /// Out of sight, as a phone says it: no frames from here, once the one
  /// already asked for is drawn.
  Future<void> away(WidgetTester tester) async {
    for (final s in const [AppLifecycleState.inactive, AppLifecycleState.hidden, AppLifecycleState.paused]) {
      tester.binding.handleAppLifecycleStateChanged(s);
    }
    await tester.pump();
    expect((tester.binding.framesEnabled, tester.binding.hasScheduledFrame), (false, false));
  }

  void back(WidgetTester tester) {
    for (final s in const [AppLifecycleState.hidden, AppLifecycleState.inactive, AppLifecycleState.resumed]) {
      tester.binding.handleAppLifecycleStateChanged(s);
    }
  }

  /// Time passes, a few frames a second (if any's drawn), and the call
  /// state's tick each second.
  Future<void> wait(WidgetTester tester, int seconds) async {
    for (var i = 0; i < seconds * 4; i++) {
      await tester.pump(const Duration(milliseconds: 250));
    }
  }

  final screen = find.byType(CallScreen, skipOffstage: false);
  final ringing = find.byType(GroupRingScreen, skipOffstage: false);

  /// The name of nobody.
  final nobody = find.textContaining('Someone', findRichText: true, skipOffstage: false);

  /// Nothing of a call for the next second, at any frame.
  Future<void> nothingUp(WidgetTester tester, String why) async {
    for (var i = 0; i < 20; i++) {
      await tester.pump(const Duration(milliseconds: 50));
      expect(screen, findsNothing, reason: why);
      expect(ringing, findsNothing, reason: why);
      expect(nobody, findsNothing, reason: why);
    }
  }

  testWidgets('a call that rang and ended in the background: the app opens on the chat', variant: _phones, (tester) async {
    await open(tester);
    await away(tester);
    phase('incoming');
    await wait(tester, 3);
    expect(store.calls.ringingUs, isTrue);
    phase('ended');
    await wait(tester, 7);
    expect(store.calls.showing, isFalse);
    expect(screen, findsNothing, reason: 'no frame was drawn');
    back(tester);
    await nothingUp(tester, 'the call is long over');
    // The next one shows.
    phase('incoming', call: '10');
    await wait(tester, 1);
    expect(screen, findsOneWidget);
    expect(find.text('Incoming voice call'), findsOneWidget);
    await close(tester);
  });

  testWidgets('opened while it rings: its screen; then why it ended, for a while, and the chat', variant: _phones, (tester) async {
    await open(tester);
    await away(tester);
    phase('incoming');
    await wait(tester, 3);
    back(tester);
    await wait(tester, 1);
    expect(screen, findsOneWidget);
    expect(find.text('Incoming voice call'), findsOneWidget);
    phase('ended');
    await wait(tester, 4);
    expect(find.text('Missed call'), findsOneWidget);
    await wait(tester, 3);
    expect(screen, findsNothing);
    // Up when the app goes, over when it's back: not even its last moment.
    phase('incoming', call: '10');
    await wait(tester, 1);
    expect(screen, findsOneWidget);
    await away(tester);
    phase('ended', call: '10');
    await wait(tester, 7);
    back(tester);
    await nothingUp(tester, 'it was over before the app came back');
    await close(tester);
  });

  testWidgets('a group’s ring that came and went in the background leaves nothing, and the next one shows', variant: _phones, (tester) async {
    await open(tester);
    await away(tester);
    ring(_fam, '5');
    await wait(tester, 2);
    expect(store.calls.groupRing?.ring, '5');
    ring(_fam, '5', over: true);
    await wait(tester, 2);
    back(tester);
    await nothingUp(tester, 'the ring is over');
    ring(_fam, '6');
    await wait(tester, 1);
    expect(ringing, findsOneWidget);
    expect(find.text('Join'), findsOneWidget);
    // Another group rings over it: its screen takes the first one's place.
    ring(_club, '7');
    await wait(tester, 1);
    expect(ringing, findsOneWidget);
    await tester.tap(find.byIcon(Icons.call_end_rounded));
    expect(guild.asked, contains('call_decline_ring 7'));
    await close(tester);
  });

  testWidgets('Answer on a group’s ring joins that ring’s call, not the next one’s if it was over first', (tester) async {
    await open(tester);
    // A chat of ours: its name is known, as Answer waits for.
    final home = await guild.call('channels', {'server': 'home'}) as Json;
    final family = [
      for (final cat in (home['categories'] as List).cast<Json>())
        for (final c in (cat['channels'] as List).cast<Json>())
          if (c['name'] == 'Family') c['group'] as String,
    ].single;
    await away(tester);
    ring(family, '5');
    await wait(tester, 1);
    store.callButton('answer');
    ring(family, '5', over: true);
    await wait(tester, 1);
    back(tester);
    await wait(tester, 1);
    ring(family, '6');
    await wait(tester, 2);
    expect(ringing, findsOneWidget);
    expect(guild.asked, isNot(contains('call_join_group')));
    store.callButton('answer');
    await wait(tester, 1);
    expect(guild.asked, contains('call_join_group'));
    expect(screen, findsOneWidget);
    await close(tester);
  });

  testWidgets('a call over with a sheet on top: the call’s screen goes, not the sheet', (tester) async {
    await open(tester);
    unawaited(startDirectCall(tester.element(find.byType(HomeScreen)), store, ada));
    phase('outgoing');
    phase('connected');
    await wait(tester, 1);
    unawaited(showModalBottomSheet<void>(context: tester.element(screen), builder: (_) => const SizedBox(height: 90, child: Text('a sheet'))));
    await wait(tester, 1);
    expect(find.text('a sheet'), findsOneWidget);
    phase('ended');
    await wait(tester, 4);
    expect(store.calls.showing, isFalse);
    expect(screen, findsNothing);
    expect(find.text('a sheet'), findsOneWidget);
    await close(tester);
  });

  testWidgets('a call core refuses opens no screen', (tester) async {
    await open(tester);
    final context = tester.element(find.byType(HomeScreen));
    // The call server turned a join away: Join waits (calls.md, Signal's call server).
    unawaited(joinGroupCall(context, store, _fam, 'Family'));
    await wait(tester, 1);
    expect(screen, findsOneWidget);
    group(_fam, 'ended', reason: 'SfuClientFailedToJoin/400');
    await wait(tester, 1);
    expect(screen, findsNothing);
    unawaited(joinGroupCall(context, store, _fam, 'Family'));
    await nothingUp(tester, 'not asked again yet');
    expect(store.calls.active, isFalse);
    await close(tester);
  });

  testWidgets('a call link opens its call’s screen once there’s a call, and none if it can’t be looked up', (tester) async {
    await open(tester);
    final context = tester.element(find.byType(HomeScreen));
    guild.instead['call_link_ask'] = () => throw NativeError('no such link');
    unawaited(joinCallLink(context, store, 'https://signal.link/call/#key=x', 'Book club'));
    await nothingUp(tester, 'there is no such call');
    // One that can, in a while: its call, never nobody's meanwhile.
    guild.instead['call_link_ask'] = () async {
      await Future<void>.delayed(const Duration(milliseconds: 300));
      return {'info': {'room': _club}};
    };
    unawaited(joinCallLink(context, store, 'https://signal.link/call/#key=y', 'Book club'));
    for (var i = 0; i < 20; i++) {
      await tester.pump(const Duration(milliseconds: 50));
      expect(nobody, findsNothing);
    }
    expect(screen, findsOneWidget);
    expect(find.text('Book club', findRichText: true), findsOneWidget);
    await close(tester);
  });

  testWidgets('End, while why it ended is still said: a call that’s over closes its screen, one that isn’t is hung up', (tester) async {
    await open(tester);
    final context = tester.element(find.byType(HomeScreen));
    unawaited(startDirectCall(context, store, ada));
    phase('outgoing');
    await wait(tester, 1);
    phase('ended', reason: 'Timeout');
    await tester.pump();
    expect(find.text('No answer'), findsOneWidget);
    await tester.tap(find.byIcon(Icons.call_end_rounded));
    await wait(tester, 1);
    expect(screen, findsNothing);
    expect(store.calls.phase, 'ended');
    unawaited(joinGroupCall(context, store, _fam, 'Family'));
    group(_fam, 'joined');
    await wait(tester, 1);
    expect(store.calls.phase, 'ended', reason: 'the last call’s, still');
    await tester.tap(find.byIcon(Icons.call_end_rounded));
    expect(guild.asked, contains('call_leave_group'));
    await close(tester);
  });

  testWidgets('a group call left: its screen goes as it was, never as nobody’s', (tester) async {
    await open(tester);
    unawaited(joinGroupCall(tester.element(find.byType(HomeScreen)), store, _fam, 'Family'));
    group(_fam, 'joined');
    await wait(tester, 1);
    expect(find.text('Family', findRichText: true), findsOneWidget);
    group(_fam, 'left');
    for (var i = 0; i < 20; i++) {
      await tester.pump(const Duration(milliseconds: 20));
      expect(nobody, findsNothing);
    }
    expect(screen, findsNothing);
    await close(tester);
  });

  testWidgets('the phone’s clock is light over a call in a light theme, opened from the background too', variant: _phones, (tester) async {
    final was = Palette.theme;
    Palette.wear(lightPalette);
    addTearDown(() => Palette.wear(was));
    await open(tester);
    // Android is told what the clock is to look like, an iPhone what's behind it.
    Brightness? clock() {
      final s = SystemChrome.latestStyle!;
      if (defaultTargetPlatform == TargetPlatform.android) return s.statusBarIconBrightness;
      return switch (s.statusBarBrightness) { Brightness.light => Brightness.dark, Brightness.dark => Brightness.light, null => null };
    }

    expect(clock(), Brightness.dark, reason: 'the chat');
    for (final hidden in [false, true]) {
      final id = hidden ? '11' : '10';
      if (hidden) await away(tester);
      phase('incoming', call: id);
      await wait(tester, 2);
      if (hidden) back(tester);
      await wait(tester, 1);
      expect(screen, findsOneWidget);
      expect(clock(), Brightness.light, reason: 'the call');
      phase('ended', call: id);
      await wait(tester, 7);
      expect(clock(), Brightness.dark, reason: 'the chat again');
      ring(_fam, id);
      await wait(tester, 1);
      expect(clock(), Brightness.light, reason: 'a group’s ring');
      ring(_fam, id, over: true);
      await wait(tester, 1);
      expect(clock(), Brightness.dark, reason: 'and the chat');
    }
    await close(tester);
  });
}
