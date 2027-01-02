// Importing Signal's backup from Settings, which opens over the channel
// drawer: once it's under way the drawer is out of the way of the card that
// says how it goes, and backing out leaves the drawer as it was.
import 'dart:typed_data';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show MethodChannel;
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/backup_import.dart';
import 'package:signal_guilds/home.dart';
import 'package:signal_guilds/native.dart' show Guild, NativeError;
import 'package:signal_guilds/notify.dart' show NativeNotify;
import 'package:signal_guilds/pure.dart';
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/theme.dart';
import 'package:signal_guilds/trays.dart';

import 'core_demo.dart';

class _Guild extends Fake implements Guild {
  _Guild(this.core);
  final CoreDemo core;

  /// What was imported.
  final imported = <Json>[];

  @override
  Stream<Json> get changes => const Stream.empty();
  @override
  Future<dynamic> call(String method, [Json params = const {}]) async {
    if (method == 'import_backup') {
      imported.add(params);
      return null;
    }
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

void main() {
  testWidgets('an import under way closes the drawer Settings opened from', (tester) async {
    // As main() does before the first screen: Settings has App lock's page.
    Pure.appLockStart(null, os: 'android', sdk: 35, fresh: true);
    final core = CoreDemo.start();
    final guild = _Guild(core);
    final store = GuildStore(guild, demo: true);
    final channels = tester.binding.defaultBinaryMessenger;
    channels.setMockMethodCallHandler(NativeNotify.ch, (c) async => null);
    const files = MethodChannel('signal_guilds/files');
    channels.setMockMethodCallHandler(files, (c) async => c.method == 'pickFolder' ? '/a/backup' : null);
    addTearDown(() => channels.setMockMethodCallHandler(files, null));
    tester.view.physicalSize = const Size(412, 915);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    Future<void> settle() async {
      for (var i = 0; i < 4; i++) {
        await tester.pump(const Duration(milliseconds: 300));
      }
    }

    await store.init();
    await tester.pumpWidget(MaterialApp(theme: buildTheme(), home: HomeScreen(store: store)));
    await settle();
    final trays = tester.state<TraysState>(find.byType(Trays));
    trays.openDrawer();
    await settle();

    Future<void> toTheImport() async {
      await tester.tap(find.byTooltip(Pure.settingsWords['title'] as String));
      await settle();
      final tile = find.byType(BackupImportTile);
      await tester.ensureVisible(tile);
      await settle();
      await tester.tap(tile);
      await settle();
      expect(find.byType(BackupImportScreen), findsOneWidget);
    }

    await toTheImport();
    await tester.tap(find.byType(BackButton));
    await settle();
    expect(find.byType(BackupImportScreen), findsNothing);
    expect(trays.isDrawerOpen, isTrue, reason: 'nothing was started');

    await toTheImport();
    final words = await guild.call('backup_import_words') as Map;
    await tester.tap(find.text(words['choose'] as String));
    await settle();
    expect(guild.imported, [{'folder': '/a/backup'}]);
    expect(find.byType(BackupImportScreen), findsNothing);
    expect(trays.isDrawerOpen, isFalse, reason: 'it would cover the card');

    await tester.pumpWidget(const SizedBox());
    store.notifier.stop();
    store.dispose();
    await tester.pump(const Duration(minutes: 1));
    core.stop();
  });
}
