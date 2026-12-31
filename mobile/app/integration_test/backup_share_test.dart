// On the device, on the demo (./dev itest; see itest.dart): what the
// platform lets out of the app's storage (AttachmentProvider.kt, the iOS
// FilesChannel's shared). A backup made here goes to the share sheet and to
// a copy; nothing else beside the account does. The widget tests
// (test/backup_ways_test.dart) have no platform to refuse them.
//
// It ends with the share sheet up: nothing is shared.

import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/attachments.dart' show NativeFiles;
import 'package:signal_guilds/backups.dart' show backupsDir;
import 'package:signal_guilds/main.dart' show appDataDir;

import 'itest.dart';

void main() {
  initBinding();

  testWidgets('a backup goes out, the account doesn’t', (tester) async {
    await openDemo(tester);
    final dir = Directory(backupsDir())..createSync(recursive: true);
    final backup = File('${dir.path}/sigcord-itest.sgbackup')..writeAsBytesSync(List.filled(1000, 7));
    addTearDown(() => backup.existsSync() ? backup.deleteSync() : null);
    final kept = File('${appDataDir()}/itest-not-a-backup.json')..writeAsStringSync('{}');
    addTearDown(kept.deleteSync);
    final inside = File('${dir.path}/half.part')..writeAsStringSync('half');
    addTearDown(inside.deleteSync);

    final refused = throwsA(isA<PlatformException>().having((e) => e.code, 'code', 'not_shared'));
    for (final f in [kept, inside, File('${dir.path}/../itest-not-a-backup.json')]) {
      await expectLater(NativeFiles.share(f.path, 'application/octet-stream'), refused, reason: f.path);
      if (Platform.isAndroid) await expectLater(NativeFiles.saveCopy(f.path), refused, reason: f.path);
    }
    await NativeFiles.share(backup.path, 'application/octet-stream');
    await pumpFor(tester, const Duration(seconds: 2));
    await shot(tester, 'backup-share');
  });
}
