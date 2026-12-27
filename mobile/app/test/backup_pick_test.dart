// A backup picked to restore (lib/backups.dart): of any size, where what's
// sent on Signal has a limit, and it holds all the account has here, so our
// copy of it goes with the screen, restored or not, or when another is
// picked. The pickers are the platforms' own; here they're faked.
import 'dart:io';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/attachments.dart' show NativeFiles, PickedFile;
import 'package:signal_guilds/backups.dart';
import 'package:signal_guilds/native.dart' show Guild, NativeError;

import 'pump_until.dart';

class _Guild extends Fake implements Guild {
  final calls = <String>[];
  String? error;
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    calls.add(method);
    if (error != null) throw NativeError(error!);
    return null;
  }
}

void main() {
  // An iPhone's copy waits with what's to be sent, Android's in a folder of
  // its own, out of the cache (AttachmentProvider.backupDir).
  for (final android in [false, true]) {
    group(android ? 'Android' : 'iPhone', () => _tests(android));
  }
}

void _tests(bool android) {
  TestWidgetsFlutterBinding.ensureInitialized();
  final messenger = TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
  const channel = MethodChannel('signal_guilds/files');
  late Directory dir, out;
  late List<Object?> asked;
  late _Guild guild;
  PlatformException? refused;
  var n = 0;

  setUp(() {
    dir = Directory.systemTemp.createTempSync('sg-backup-pick-');
    out = Directory('${dir.path}/${android ? 'picked-backup' : 'outgoing'}')..createSync();
    asked = [];
    guild = _Guild();
    refused = null;
    messenger.setMockMethodCallHandler(channel, (call) async {
      if (call.method == 'outgoingDir') return '${dir.path}/outgoing';
      if (call.method == 'pickerDir') return '${dir.path}/${android ? 'picked-backup' : 'app.sigcord-Inbox'}';
      if (call.method != 'pick') return null;
      asked.add(call.arguments);
      if (refused != null) throw refused!;
      final f = File('${out.path}/${n++}/owls-$n.sgbackup')
        ..createSync(recursive: true)
        ..writeAsStringSync('all of it');
      return {'path': f.path, 'name': 'owls-$n.sgbackup', 'size': 250000000, 'mime': ''};
    });
  });
  tearDown(() {
    messenger.setMockMethodCallHandler(channel, null);
    dir.deleteSync(recursive: true);
  });

  int left() => out.listSync().length;

  Future<void> open(WidgetTester tester) async {
    await tester.pumpWidget(MaterialApp(
      home: Builder(
        builder: (context) => TextButton(
          onPressed: () => Navigator.of(context).push<bool>(MaterialPageRoute(builder: (_) => RestoreScreen(guild: guild))),
          child: const Text('go'),
        ),
      ),
    ));
    await tester.tap(find.text('go'));
    await tester.pumpAndSettle();
  }

  Future<void> pick(WidgetTester tester) async {
    await tester.tap(find.byIcon(Icons.folder_open_rounded));
    await tester.pumpAndSettle();
  }

  testWidgets('a big one is taken, kept while it may be tried again, and gone once restored', (tester) async {
    await open(tester);
    await pick(tester);
    expect(asked, [
      {'images': false, 'media': false, 'backup': true}
    ], reason: 'no limit for a backup');
    expect(find.textContaining('250 MB'), findsOneWidget);
    await tester.enterText(find.byType(TextField), 'abcd');
    await tester.pump();
    guild.error = 'Couldn’t restore: that isn’t a recovery key.';
    await tester.tap(find.text('Restore and continue'));
    await tester.pumpAndSettle();
    expect(left(), 1, reason: 'the key may be typed again');
    guild.error = null;
    await tester.tap(find.text('Restore and continue'));
    await tester.pumpAndSettle();
    expect(guild.calls, ['restore_backup', 'restore_backup']);
    await pumpUntil(tester, () => left() == 0, 'our copy to go');
  });

  testWidgets('another picked, and starting fresh, leave none', (tester) async {
    await open(tester);
    await pick(tester);
    await pick(tester);
    await pumpUntil(tester, () => left() == 1, 'the first to go');
    expect(out.listSync(recursive: true).whereType<File>().single.path, endsWith('owls-$n.sgbackup'));
    await tester.tap(find.text('Start fresh instead'));
    await tester.pumpAndSettle();
    await pumpUntil(tester, () => left() == 0, 'our copy to go');
  });

  testWidgets('a copy that went away meanwhile isn’t named any more', (tester) async {
    await open(tester);
    await pick(tester);
    await tester.enterText(find.byType(TextField), 'abcd');
    await tester.pump();
    out.listSync().single.deleteSync(recursive: true);
    guild.error = 'That copy is gone: pick the file again.';
    await tester.tap(find.text('Restore and continue'));
    await tester.pumpAndSettle();
    expect(find.text('That copy is gone: pick the file again.'), findsOneWidget);
    expect(find.text('Pick the backup file'), findsOneWidget);
    await pick(tester);
    expect(find.textContaining('That copy is gone'), findsNothing);
    expect(find.text('owls-$n.sgbackup'), findsOneWidget);
    guild.error = null;
    await tester.tap(find.text('Restore and continue'));
    await tester.pumpAndSettle();
    await pumpUntil(tester, () => left() == 0, 'our copy to go');
  });

  testWidgets('one that can’t be copied in says why, in words', (tester) async {
    refused = PlatformException(code: 'read_failed', message: 'There isn’t enough free space on this phone for a copy of it');
    await open(tester);
    await pick(tester);
    expect(find.text('There isn’t enough free space on this phone for a copy of it'), findsOneWidget);
    expect(find.byIcon(Icons.folder_open_rounded), findsOneWidget, reason: 'to try again');
  });

  test('a picker that couldn’t says why in words wherever it’s shown', () async {
    refused = PlatformException(code: 'read_failed', message: 'Files over 100 MB can’t be sent on Signal');
    for (final pick in [NativeFiles.pick, NativeFiles.pickBackup, NativeFiles.pickMany]) {
      await expectLater(pick, throwsA(predicate((e) => '$e' == 'Files over 100 MB can’t be sent on Signal')));
    }
  });

  test('only our own copy is ever removed', () async {
    final theirs = File('${dir.path}/Downloads/owls.sgbackup')
      ..createSync(recursive: true)
      ..writeAsStringSync('x');
    PickedFile at(String path) => PickedFile(path: path, name: 'owls.sgbackup', size: 1, mime: '');
    await NativeFiles.drop(at(theirs.path));
    // Not in a folder of its own: that would be all of them.
    final loose = File('${out.path}/loose.sgbackup')..writeAsStringSync('x');
    await NativeFiles.drop(at(loose.path));
    expect((theirs.existsSync(), loose.existsSync()), (true, true));
  });
}
