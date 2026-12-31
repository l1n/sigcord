// A backup's ways off the phone (backups.dart): a copy where the person
// says and the share sheet, that each says when it didn't work, and what's
// still in the app's storage, to delete.
import 'dart:async';
import 'dart:io';

import 'package:flutter/foundation.dart';
// ignore: deprecated_member_use (the SDK’s Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/backups.dart';

const _path = '/data/backups/sigcord-2026-12-31-0848.sgbackup';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  final messenger = TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
  const files = MethodChannel('signal_guilds/files');
  late List<String> asked;
  late Future<Object?> Function(String method) answer;

  setUp(() {
    asked = [];
    answer = (_) async => null;
    messenger.setMockMethodCallHandler(files, (call) {
      asked.add('${call.method} ${(call.arguments as Map)['path']}');
      return answer(call.method);
    });
  });
  tearDown(() => messenger.setMockMethodCallHandler(files, null));

  Future<void> on(TargetPlatform platform, Future<void> Function() f) async {
    debugDefaultTargetPlatformOverride = platform;
    try {
      await f();
    } finally {
      debugDefaultTargetPlatformOverride = null;
    }
  }

  Future<void> show(WidgetTester tester) => tester.pumpWidget(const MaterialApp(home: Scaffold(body: BackupWays(path: _path))));

  testWidgets('a copy is saved where they say, and says how it went', (tester) async {
    await on(TargetPlatform.android, () async {
      await show(tester);
      final copied = Completer<Object?>();
      answer = (_) => copied.future;
      await tester.tap(find.text('Save a copy'));
      await tester.pump();
      expect(asked, ['saveCopy $_path']);
      expect(find.text('Saving…'), findsOneWidget);
      await tester.tap(find.text('Saving…'));
      expect(asked, hasLength(1), reason: 'one at a time');
      copied.complete(true);
      await tester.pumpAndSettle();
      expect(find.text('Saved a copy.'), findsOneWidget);

      answer = (_) async => false;
      await tester.tap(find.text('Save a copy'));
      await tester.pumpAndSettle();
      expect(find.textContaining('Couldn’t save a copy there'), findsOneWidget);
      expect(find.text('Saved a copy.'), findsNothing);

      // Nowhere chosen: nothing happened.
      answer = (_) async => null;
      await tester.tap(find.text('Save a copy'));
      await tester.pumpAndSettle();
      expect(find.textContaining('a copy there'), findsNothing);
      expect(find.text('Saved a copy.'), findsNothing);
    });
  });

  testWidgets('a share that can’t start says so', (tester) async {
    await on(TargetPlatform.android, () async {
      await show(tester);
      await tester.tap(find.text('Share'));
      await tester.pumpAndSettle();
      expect(asked, ['share $_path']);
      expect(find.text('Couldn’t share it.'), findsNothing);
      answer = (_) => throw PlatformException(code: 'not_shared');
      await tester.tap(find.text('Share'));
      await tester.pumpAndSettle();
      expect(find.text('Couldn’t share it.'), findsOneWidget);
    });
  });

  testWidgets('iOS saves from its share sheet', (tester) async {
    await on(TargetPlatform.iOS, () async {
      await show(tester);
      expect(find.text('Save a copy'), findsNothing);
      expect(find.text('Share'), findsOneWidget);
    });
  });

  testWidgets('what’s still here is listed, newest first, and can go', (tester) async {
    final dir = Directory.systemTemp.createTempSync('kept-backups');
    addTearDown(() => dir.deleteSync(recursive: true));
    File file(String name) => File('${dir.path}/$name');
    file('sigcord-2026-12-30-1200.sgbackup').writeAsBytesSync(List.filled(2048, 0));
    file('sigcord-2026-12-31-0848.sgbackup').writeAsBytesSync(List.filled(4096, 0));
    file('half.part').writeAsBytesSync([0]);
    await tester.pumpWidget(MaterialApp(home: Scaffold(body: SingleChildScrollView(child: KeptBackups(dir: dir.path)))));
    final old = find.textContaining('12-30-1200.sgbackup'), last = find.textContaining('12-31-0848.sgbackup');
    expect(tester.getTopLeft(last).dy, lessThan(tester.getTopLeft(old).dy));
    expect(find.textContaining('.part'), findsNothing);

    await tester.tap(find.text('Delete').first);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(file('sigcord-2026-12-31-0848.sgbackup').existsSync(), isTrue);

    await tester.tap(find.text('Delete').first);
    await tester.pumpAndSettle();
    await tester.tap(find.descendant(of: find.byType(AlertDialog), matching: find.text('Delete')));
    await tester.pumpAndSettle();
    expect(file('sigcord-2026-12-31-0848.sgbackup').existsSync(), isFalse);
    expect(last, findsNothing);
    expect(old, findsOneWidget);
  });

  testWidgets('with none, nothing is said', (tester) async {
    await tester.pumpWidget(const MaterialApp(home: Scaffold(body: KeptBackups(dir: '/nowhere/backups'))));
    expect(find.byType(Text), findsNothing);
  });
}
