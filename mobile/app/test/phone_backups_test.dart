import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

/// Nothing of ours goes into Google's or Apple's backups, or to a new phone
/// with Android's copy (docs/design/encryption-at-rest.md, The phones' own
/// backups): a restored copy is a second copy of a linked device.
void main() {
  const main = 'android/app/src/main';
  const domains = ['root', 'file', 'database', 'sharedpref', 'external', 'device_root', 'device_file', 'device_database', 'device_sharedpref'];

  void excludesAll(String xml, String section) {
    final part = RegExp('<$section>(.*?)</$section>', dotAll: true).firstMatch(xml)?[1];
    expect(part, isNotNull, reason: section);
    expect([for (final m in RegExp(r'<exclude domain="(\w+)" path="\."/>').allMatches(part!)) m[1]], domains, reason: section);
    expect(part, isNot(contains('<include')), reason: section);
  }

  test('Android backs up and copies over nothing', () {
    final m = File('$main/AndroidManifest.xml').readAsStringSync();
    final app = RegExp(r'<application\b[^>]*>').firstMatch(m)![0]!;
    expect(app, contains('android:allowBackup="false"'));
    expect(app, contains('android:dataExtractionRules="@xml/data_extraction_rules"'));
    expect(app, contains('android:fullBackupContent="@xml/full_backup_content"'));
    // No flavour or build type says otherwise.
    for (final f in Directory('android/app/src').listSync(recursive: true).whereType<File>()) {
      if (!f.path.endsWith('AndroidManifest.xml') || f.path.endsWith('main/AndroidManifest.xml')) continue;
      expect(f.readAsStringSync(), isNot(matches(RegExp('allowBackup|dataExtractionRules|fullBackupContent'))), reason: f.path);
    }
    final rules = File('$main/res/xml/data_extraction_rules.xml').readAsStringSync();
    excludesAll(rules, 'cloud-backup');
    excludesAll(rules, 'device-transfer');
    excludesAll(File('$main/res/xml/full_backup_content.xml').readAsStringSync(), 'full-backup-content');
  });

  test('iOS marks our folders at every start, before Dart', () {
    final d = File('ios/Runner/AppDelegate.swift').readAsStringSync();
    final start = d.substring(d.indexOf('didFinishLaunchingWithOptions'));
    expect(start.indexOf('keepOutOfBackups()'), inExclusiveRange(0, start.indexOf('FlutterViewController(')));
    // The folder Dart keeps everything in (appDataDir).
    expect(d, contains('appendingPathComponent("signal-guilds"'));
    expect(File('lib/main.dart').readAsStringSync(), contains("Library/Application Support/signal-guilds'"));
  });
}
