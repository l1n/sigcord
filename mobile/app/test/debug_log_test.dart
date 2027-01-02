// Settings → Debug log. The native library isn't loaded under `flutter
// test`: the log is faked (guild-log tests the real one, scrubbing and
// rotation included, and guild-ffi the send on the mock network).
import 'dart:io';

import 'package:flutter/services.dart';
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/debug_log.dart';
import 'package:signal_guilds/pure.dart';
import 'package:signal_guilds/store.dart' show Json;

class FakeLog implements LogSource {
  var bytes = 3400000;
  var tail = '2026-12-15 09:30:05.120Z INFO guild_ffi: session starting demo=true\n'
      '2026-12-15 09:30:06.004Z WARN native: SGCalls: proceed: …a1b';
  final exported = <(String, String)>[];
  final reported = <(String, int)>[];
  var cleared = 0;

  @override
  Future<Json> info(int lines) async => {'on': true, 'dir': '/data/logs', 'bytes': bytes, 'tail': tail};

  @override
  Future<String> export(String dir, String backend) async {
    exported.add((dir, backend));
    return '$dir/sigcord-debug-2026-12-15.txt';
  }

  @override
  Future<String> report(String backend, int maxBytes) async {
    reported.add((backend, maxBytes));
    return 'sigcord debug log\nBackend: $backend\n$tail';
  }

  @override
  Future<void> clear() async {
    cleared++;
    bytes = 120;
    tail = '2026-12-15 09:31:00.000Z INFO guild_log: sigcord 1.0.0 (1) started';
  }
}

const dev = '1b9e4a2c-3d4f-4a5b-8c6d-7e8f9a0b1c2d';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  final messenger = TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
  const files = MethodChannel('signal_guilds/files');
  String? clipboard;

  setUp(() {
    clipboard = null;
    messenger.setMockMethodCallHandler(files, (call) async => call.method == 'tempDir' ? '/cache/shared' : null);
    messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
      if (call.method == 'Clipboard.setData') clipboard = (call.arguments as Map)['text'] as String;
      return null;
    });
  });
  tearDown(() {
    messenger.setMockMethodCallHandler(files, null);
    messenger.setMockMethodCallHandler(SystemChannels.platform, null);
  });

  Future<void> open(WidgetTester tester, Widget w) async {
    await tester.pumpWidget(MaterialApp(home: w));
    await tester.pumpAndSettle();
  }

  testWidgets('shows the size and last lines; Share says what’s in it first', (tester) async {
    final log = FakeLog();
    final shared = <String>[];
    await open(tester, DebugLogScreen(backend: 'demo', source: log, share: (p) async => shared.add(p)));
    expect(find.text('3.4 MB'), findsOneWidget, reason: 'core’s sizes, in thousands');
    expect(find.textContaining('session starting'), findsOneWidget);
    expect(find.text(logNote), findsOneWidget);

    // The note, then cancel: nothing leaves.
    await tester.tap(find.text('Share'));
    await tester.pumpAndSettle();
    expect(find.descendant(of: find.byType(AlertDialog), matching: find.text(logNote)), findsOneWidget);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(log.exported, isEmpty);
    expect(shared, isEmpty);

    // Again, and share: the file goes to the sheet from the shared folder.
    await tester.tap(find.text('Share'));
    await tester.pumpAndSettle();
    await tester.tap(find.descendant(of: find.byType(AlertDialog), matching: find.text('Share')));
    await tester.pumpAndSettle();
    expect(log.exported, [('/cache/shared', 'demo')]);
    expect(shared, ['/cache/shared/sigcord-debug-2026-12-15.txt']);
  });

  testWidgets('Copy puts the header and the newest lines on the clipboard', (tester) async {
    final log = FakeLog();
    await open(tester, DebugLogScreen(backend: 'Signal', source: log));
    await tester.tap(find.text('Copy Log'));
    await tester.pumpAndSettle();
    expect(log.reported, [('Signal', copyBytes)]);
    expect(clipboard, startsWith('sigcord debug log\nBackend: Signal\n'));
    expect(find.textContaining('Copied.'), findsOneWidget);
  });

  testWidgets('Clear asks, then starts the log afresh', (tester) async {
    final log = FakeLog();
    await open(tester, DebugLogScreen(backend: 'demo', source: log));
    await tester.tap(find.text('Clear'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(log.cleared, 0);
    await tester.tap(find.text('Clear'));
    await tester.pumpAndSettle();
    await tester.tap(find.descendant(of: find.byType(AlertDialog), matching: find.text('Clear')));
    await tester.pumpAndSettle();
    expect(log.cleared, 1);
    expect(find.text('120 B'), findsOneWidget);
    expect(find.textContaining('started'), findsOneWidget);
  });

  testWidgets('Send to Developer: hidden without a developer or in the demo', (tester) async {
    Future<dynamic> core(String m, [Json p = const {}]) async => fail('nothing is sent');
    // No developer in update.json.
    await open(tester, DebugLogScreen(backend: 'Signal', source: FakeLog(), call: core));
    expect(find.text('Send to Developer'), findsNothing);
    // The demo (or before linking) has no call to send with.
    await open(tester, DebugLogScreen(backend: 'demo', developer: dev, source: FakeLog()));
    expect(find.text('Send to Developer'), findsNothing);
  });

  testWidgets('Send to Developer asks first, then sends the log to that ACI', (tester) async {
    final calls = <(String, Json)>[];
    Future<dynamic> core(String m, [Json p = const {}]) async {
      calls.add((m, p));
      return 1765790000000;
    }

    await open(tester, DebugLogScreen(backend: 'Signal', developer: dev, source: FakeLog(), call: core));
    await tester.tap(find.text('Send to Developer'));
    await tester.pumpAndSettle();
    expect(find.text((Pure.debugLogWords['send'] as Map)['body'] as String), findsOneWidget);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(calls, isEmpty);

    await tester.tap(find.text('Send to Developer'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Send'));
    await tester.pumpAndSettle();
    expect(calls, hasLength(1));
    final (method, p) = calls.single;
    expect(method, 'debug_log_send');
    expect(p['developer'], dev);
    expect(p['dir'], '/cache/shared');
    expect(p['backend'], 'Signal');
    expect(p['platform'], isNotEmpty);
    expect(find.textContaining('Sent.'), findsOneWidget);
  });

  // Read by core (tests/vectors/update_config.json has the rest), through
  // sg_pure: a host build of guild-ffi.
  test('the developer comes from update.json, an ACI or nothing', () async {
    expect(parseDeveloper('{"developer": ""}'), '');
    expect(parseDeveloper('{"invite_link": ""}'), '');
    expect(parseDeveloper('{"developer": "+15551234567"}'), '');
    expect(parseDeveloper('not json'), '');
    expect(parseDeveloper('{"developer": " ${dev.toUpperCase()} "}'), dev);
    // Shipped empty, until the developer fills it in.
    expect(await loadDeveloper(), parseDeveloper(await rootBundle.loadString('assets/update.json')));
  }, skip: Platform.environment['SG_FFI_HOST_LIB'] != null || File(Pure.hostLibrary).existsSync() ? null : 'no host build of guild-ffi');

  test('errors are described without their later lines', () {
    final d = describeError(const FormatException('Unexpected character\nwhat someone typed'), StackTrace.fromString('#0 a\n#1 b\n#2 c'), frames: 2);
    expect(d, 'FormatException: Unexpected character\n#0 a\n#1 b');
  });
}
