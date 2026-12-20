// Shake to open the debug log (lib/shake.dart). The phone's side is faked
// on its channel: "shake" comes in as Shake.kt and AppDelegate.swift send
// it, and "listen" is answered and recorded. The log itself isn't loaded
// under `flutter test` (debug_log_test.dart fakes it); here it only has to
// open.
import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart';
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/calls.dart';
import 'package:signal_guilds/debug_log.dart';
import 'package:signal_guilds/shake.dart';

import 'calls_test.dart' show FakeCalls;

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  final messenger = TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
  const channel = MethodChannel('signal_guilds/shake');
  const files = MethodChannel('signal_guilds/files');

  late Directory dir;
  late File file;
  late ShakeToOpen shake;
  late GlobalKey<NavigatorState> nav;

  /// What Dart told the phone ("listen"), in order.
  late List<bool> told;

  /// What the phone answers "listen" with: it can tell shakes.
  var sensor = true;

  setUp(() {
    told = [];
    sensor = true;
    debugLogOpen = false;
    messenger.setMockMethodCallHandler(channel, (call) async {
      if (call.method == 'listen') told.add((call.arguments as Map)['on'] as bool);
      return sensor;
    });
    messenger.setMockMethodCallHandler(files, (call) async => call.method == 'tempDir' ? '/cache/shared' : null);
    dir = Directory.systemTemp.createTempSync('shake_test');
    file = File('${dir.path}/shake.json');
    nav = GlobalKey<NavigatorState>();
    shake = ShakeToOpen()..start(file, nav);
  });
  tearDown(() {
    shake.stop();
    messenger.setMockMethodCallHandler(channel, null);
    messenger.setMockMethodCallHandler(files, null);
    dir.deleteSync(recursive: true);
  });

  Future<void> app(WidgetTester tester, {Widget? body}) async {
    await tester.pumpWidget(MaterialApp(
      navigatorKey: nav,
      navigatorObservers: [shake.routes],
      home: Scaffold(body: body ?? const Center(child: Text('home'))),
    ));
    await tester.pumpAndSettle();
  }

  /// The phone was shaken, as it says so.
  Future<void> shaken(WidgetTester tester) async {
    await messenger.handlePlatformMessage(channel.name, const StandardMethodCodec().encodeMethodCall(const MethodCall('shake')), (_) {});
    await tester.pumpAndSettle();
  }

  // Pages under the top one are offstage: count those too, or a second
  // Debug log over the first would look like one.
  Finder logs() => find.byType(DebugLogScreen, skipOffstage: false);

  testWidgets('a shake opens Debug log once, not twice, and again once it’s closed', (tester) async {
    await app(tester);
    expect(told, [true], reason: 'on by default, and the phone is told');
    await shaken(tester);
    expect(logs(), findsOneWidget);
    // Before linking: as the start screen opens it, with nothing to send with.
    final screen = tester.widget<DebugLogScreen>(logs());
    expect((screen.backend, screen.call), (notLinked, null));
    expect(find.text('Opened by shaking the phone.'), findsOneWidget);
    expect(shake.whyNot(), 'open');

    await shaken(tester);
    await shaken(tester);
    expect(logs(), findsOneWidget);

    nav.currentState!.pop();
    await tester.pumpAndSettle();
    expect(logs(), findsNothing);
    expect(shake.whyNot(), isNull);
    await shaken(tester);
    expect(logs(), findsOneWidget);
  });

  testWidgets('Settings’ Debug log, already open, isn’t opened again by a shake', (tester) async {
    await app(tester);
    showDebugLog(nav.currentContext!, backend: 'demo');
    await tester.pumpAndSettle();
    expect(find.text('Opened by shaking the phone.'), findsNothing);
    await shaken(tester);
    expect(logs(), findsOneWidget);
  });

  testWidgets('off, a shake does nothing, and the phone stops listening', (tester) async {
    await app(tester);
    shake.set(false);
    await tester.pumpAndSettle();
    expect(told, [true, false]);
    expect(file.readAsStringSync(), '{"on":false}');
    expect(shake.whyNot(), 'off');
    await shaken(tester);
    expect(logs(), findsNothing);

    // Kept: the next start reads it.
    final again = ShakeToOpen(channel: const MethodChannel('signal_guilds/shake-again'))..start(file, nav);
    expect(again.on, isFalse);
    again.stop();

    shake.set(true);
    await shaken(tester);
    expect(logs(), findsOneWidget);
  });

  test('on unless saved off; an unreadable file is on', () {
    final fresh = ShakeToOpen(channel: const MethodChannel('signal_guilds/shake-fresh'));
    fresh.start(File('${dir.path}/none.json'), GlobalKey());
    expect(fresh.on, isTrue);
    file.writeAsStringSync('not json');
    fresh.start(file, GlobalKey());
    expect(fresh.on, isTrue);
    file.writeAsStringSync('{"on": false}');
    fresh.start(file, GlobalKey());
    expect(fresh.on, isFalse);
    fresh.stop();
  });

  testWidgets('Turn off, on the log a shake opened, turns the setting off', (tester) async {
    await app(tester);
    await shaken(tester);
    await tester.tap(find.text('Turn off'));
    await tester.pumpAndSettle();
    expect(shake.on, isFalse);
    expect(told.last, isFalse);
    expect(find.textContaining('Shaking is off.'), findsOneWidget);
  });

  testWidgets('not during a call: placing one, one ringing us, a group’s ring', (tester) async {
    final opened = <String>[];
    Future<void> open(BuildContext context, VoidCallback off) {
      opened.add('account');
      return showDebugLog(context, backend: 'demo', shakeOff: off);
    }

    await app(tester);
    final controllers = <CallController>[];
    // [calls] as the open account's, instead of the one before.
    void account(CallController calls) {
      controllers.add(calls);
      shake.enter(ShakeAccount(open: open, calls: calls));
    }

    // Placing a call: its screen is up.
    final placing = CallController(FakeCalls());
    account(placing);
    await placing.call('grace', title: 'Grace');
    expect(placing.active, isTrue);
    expect(shake.whyNot(), 'call');
    await shaken(tester);
    expect(logs(), findsNothing);

    // Ada calling us.
    final f = FakeCalls();
    final incoming = CallController(f);
    account(incoming);
    f.send({'event': 'phase', 'peer': 'ada', 'call': '9', 'phase': 'incoming', 'video': false});
    f.send({'event': 'phase', 'peer': 'ada', 'call': '9', 'phase': 'ringing'});
    await tester.pump();
    expect(incoming.ringingUs, isTrue);
    expect(shake.whyNot(), 'call');

    // A group's call ringing us.
    final g = FakeCalls();
    final ring = CallController(g)..me = 'me';
    account(ring);
    // Group ids as Signal's are (32 bytes, base64): core reads them.
    g.send({'event': 'group_ring', 'group': base64Encode(List<int>.filled(32, 3)), 'ring': '-5', 'from': 'linus', 'update': 'requested'});
    await tester.pump();
    expect(ring.groupRing, isNotNull);
    expect(shake.whyNot(), 'call');

    // No call: the account's Debug log.
    account(CallController(FakeCalls()));
    expect(shake.whyNot(), isNull);
    await shaken(tester);
    expect(opened, ['account']);
    expect(tester.widget<DebugLogScreen>(logs()).backend, 'demo');

    for (final c in controllers) {
      c.dispose();
    }
  });

  testWidgets('not over a dialog or a sheet, nor while typing', (tester) async {
    await app(tester, body: const Padding(padding: EdgeInsets.all(40), child: TextField(key: Key('box'))));
    showDialog<void>(context: nav.currentContext!, builder: (_) => const AlertDialog(content: Text('Block Ada?')));
    await tester.pumpAndSettle();
    expect(shake.whyNot(), 'dialog');
    await shaken(tester);
    expect(logs(), findsNothing);
    nav.currentState!.pop();
    await tester.pumpAndSettle();

    showModalBottomSheet<void>(context: nav.currentContext!, builder: (_) => const Text('settings'));
    await tester.pumpAndSettle();
    expect(shake.whyNot(), 'dialog');
    await shaken(tester);
    expect(logs(), findsNothing);
    nav.currentState!.pop();
    await tester.pumpAndSettle();

    // Typing: the box focused and the keyboard up.
    await tester.tap(find.byKey(const Key('box')));
    tester.view.viewInsets = const FakeViewPadding(bottom: 800);
    addTearDown(tester.view.resetViewInsets);
    await tester.pumpAndSettle();
    expect(shake.whyNot(), 'typing');
    await shaken(tester);
    expect(logs(), findsNothing);

    // The keyboard put away (Android's Back), the box still focused: not typing.
    tester.view.resetViewInsets();
    await tester.pumpAndSettle();
    expect(FocusManager.instance.primaryFocus?.context?.findAncestorStateOfType<EditableTextState>(), isNotNull);
    await shaken(tester);
    expect(logs(), findsOneWidget);
  });

  testWidgets('a page replaced keeps the routes right', (tester) async {
    await app(tester);
    nav.currentState!.pushReplacement(MaterialPageRoute<void>(builder: (_) => const Scaffold(body: Text('home again'))));
    await tester.pumpAndSettle();
    expect(shake.routes.top, isA<MaterialPageRoute<void>>());
    showDialog<void>(context: nav.currentContext!, builder: (_) => const AlertDialog(content: Text('?')));
    await tester.pumpAndSettle();
    expect(shake.whyNot(), 'dialog');
    nav.currentState!.pop();
    await tester.pumpAndSettle();
    expect(shake.whyNot(), isNull);
  });

  testWidgets('the setting in Settings', (tester) async {
    await tester.pumpWidget(MaterialApp(home: Scaffold(body: ShakeTile(shake: shake))));
    await tester.pumpAndSettle();
    expect(find.text('Shake to open debug log'), findsOneWidget);
    expect(tester.widget<SwitchListTile>(find.byType(SwitchListTile)).value, isTrue);
    await tester.tap(find.text('Shake to open debug log'));
    await tester.pumpAndSettle();
    expect((shake.on, told.last), (false, false));
    expect(tester.widget<SwitchListTile>(find.byType(SwitchListTile)).value, isFalse);
  });

  testWidgets('a phone with no accelerometer shows the setting off, and why', (tester) async {
    sensor = false;
    shake.set(true);
    await tester.pumpWidget(MaterialApp(home: Scaffold(body: ShakeTile(shake: shake))));
    await tester.pumpAndSettle();
    expect(shake.available, isFalse);
    final tile = tester.widget<SwitchListTile>(find.byType(SwitchListTile));
    expect((tile.value, tile.onChanged), (false, null));
    expect(find.text('This phone has no motion sensor.'), findsOneWidget);
  });
}
