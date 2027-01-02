// On the device, on the demo (./dev itest; see itest.dart): files that
// Signal has deleted (lib/files_again.dart, docs/design/files-again.md), a
// strip of a picture, a voice message, a file and a photo, asked for and
// then nobody's, in dark and light; and the switch for sharing ours.

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/appearance.dart';
import 'package:signal_guilds/data_storage.dart';
import 'package:signal_guilds/files_again.dart';
import 'package:signal_guilds/home.dart' show HomeScreen;
import 'package:signal_guilds/store.dart' show Json;
import 'package:signal_guilds/theme.dart' show defaultPalette;

import 'itest.dart';

Finder _key(String k) => find.byKey(ValueKey(k));

void main() {
  initBinding();

  /// A page already open keeps the look it was opened with: [then] opens it.
  Future<void> both(WidgetTester tester, String name, {Future<void> Function()? then}) async {
    for (final mode in [defaultPalette.id, 'light']) {
      Appearance.instance.choose(mode);
      await pumpFor(tester, const Duration(milliseconds: 800));
      await then?.call();
      await shot(tester, '$name-${mode == 'light' ? 'light' : 'dark'}');
    }
    Appearance.instance.choose(defaultPalette.id);
    await pumpFor(tester, const Duration(milliseconds: 300));
  }

  testWidgets('deleted files say so where they’d be', (tester) async {
    final store = await openDemo(tester);
    addTearDown(() => Appearance.instance.choose(defaultPalette.id));
    await openChannel(tester, store, 'general');
    // Opened at its NEW line, the chat shows nothing of what comes below it.
    Future<void> newest(Finder f) async {
      final jump = _key('jump-to-present');
      await pumpUntil(tester, () => f.evaluate().isNotEmpty || jump.hitTestable().evaluate().isNotEmpty, 'the newest, or the way there');
      if (jump.hitTestable().evaluate().isNotEmpty) await tapStill(tester, jump);
      await showsUp(tester, f);
    }

    for (final quick in [false, true]) {
      final files = (await store.guild.call('demo_deleted_files', {'group': store.group, 'quick': quick}) as List).cast<Json>();
      final photo = files.last['id'] as String;
      await newest(_key('gone-$photo'));
      final box = tester.getSize(_key('gone-$photo'));
      if (quick) await showsUp(tester, _key('ask-$photo'));
      expect(tester.getSize(_key('gone-$photo')), box, reason: 'its button makes it no larger');
      await both(tester, quick ? 'files-again-nobody' : 'files-again-asking');
      if (!quick) continue;
      // What the demo's people say meanwhile pushes it up.
      await reveal(tester, _key('ask-$photo'));
      await tapStill(tester, _key('ask-$photo'));
      await goesAway(tester, _key('ask-$photo'));
      expect(_key('gone-$photo'), findsOneWidget, reason: 'it’s being asked for');
      expect(find.byType(GoneFile), findsWidgets);
    }
  });

  testWidgets('sharing ours is put off', (tester) async {
    final store = await openDemo(tester);
    addTearDown(() => Appearance.instance.choose(defaultPalette.id));
    Future<void> page() async {
      Navigator.of(tester.element(find.byType(HomeScreen, skipOffstage: false))).popUntil((r) => r.isFirst);
      await pumpFor(tester, const Duration(milliseconds: 600));
      unawaited(showDataStorage(tester.element(find.byType(HomeScreen)), store));
      await showsUp(tester, _key('manage-storage'));
      await tester.scrollUntilVisible(_key('switch-share_files'), 160, scrollable: find.byType(Scrollable).last);
    }

    await page();
    bool on() => tester.widget<SwitchListTile>(_key('switch-share_files')).value;
    expect(on(), isTrue, reason: 'on at first');
    await shot(tester, 'files-again-switch-on');
    await tapStill(tester, _key('switch-share_files'));
    await pumpUntil(tester, () => !on(), 'off');
    await both(tester, 'files-again-switch-off', then: page);
    expect(on(), isFalse, reason: 'and stays off');
  });
}
