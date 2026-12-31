// On the device, on the demo (./dev itest; see itest.dart): the channel
// list's Home button (home_button.dart) with nobody waiting, one, two, three
// and more, dark and light, with a banner over the chat, and with Home open. docs/design/app-badge.md,
// Who's waiting.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/appearance.dart';
import 'package:signal_guilds/dms.dart' show PersonAvatar;
import 'package:signal_guilds/home_button.dart';
import 'package:signal_guilds/move_offer.dart' show MoveBanner;
import 'package:signal_guilds/store.dart';
import 'package:signal_guilds/theme.dart' show defaultPalette;
import 'package:signal_guilds/trays.dart';
import 'package:signal_guilds/updates.dart' show UpdateNative;

import 'itest.dart';

void main() {
  initBinding();

  testWidgets('Home’s button shows who’s waiting', (tester) async {
    final store = await openDemo(tester);
    addTearDown(() => Appearance.instance.choose(defaultPalette.id));
    final button = find.byType(HomeButton);
    List<String> faces() =>
        [for (final a in tester.widgetList<PersonAvatar>(find.descendant(of: button, matching: find.byType(PersonAvatar)))) a.name].reversed.toList();
    Future<void> shows(String name, List<String> want) async {
      await pumpUntil(tester, () => faces().join(', ') == want.join(', '), 'faces of $want');
      // The photos.
      await pumpFor(tester, const Duration(seconds: 1));
      await shot(tester, 'home-$name');
      Appearance.instance.choose('light');
      await shot(tester, 'home-$name-light');
      Appearance.instance.choose(defaultPalette.id);
    }

    // Nothing else comes while we look: Linus says hi a little after the
    // start, before the demo makes its events (demo_extras); after that its
    // bots post in servers.
    tester.state<TraysState>(find.byType(Trays)).openDrawer();
    await showsUp(tester, find.text('2 Events'));
    final home = await store.guild.call('channels', {'server': 'home'}) as Json;
    for (final c in (home['categories'] as List).cast<Json>()) {
      for (final ch in (c['channels'] as List).cast<Json>()) {
        await store.markReadIn(ch['group'] as String);
      }
    }
    await showsUp(tester, button);
    await shows('nobody', []);
    expect(find.byKey(const ValueKey('home-icon')), findsOneWidget);

    Future<void> writes(String who) => store.guild.call('demo_writes', {'who': who, 'text': 'are you there?'});
    await writes('Ada');
    await shows('one', ['Ada']);
    await writes('Linus');
    await shows('two', ['Linus', 'Ada']);
    await writes('Grace');
    await shows('three', ['Grace', 'Linus', 'Ada']);

    // The new sigcord found on this phone: its banner is the chat's, and
    // moves nothing here.
    final at = tester.getRect(button);
    final native = tester.binding.defaultBinaryMessenger;
    native.setMockMethodCallHandler(UpdateNative.ch, (c) async => c.method == 'moveState' ? {'old': true, 'pinned': true} : null);
    await store.updates.beside.refresh();
    await showsUp(tester, find.byType(MoveBanner));
    expect(tester.getRect(button), at);
    await shows('banner', ['Grace', 'Linus', 'Ada']);
    native.setMockMethodCallHandler(UpdateNative.ch, (c) async => c.method == 'moveState' ? <String, dynamic>{} : null);
    await store.updates.beside.refresh();
    native.setMockMethodCallHandler(UpdateNative.ch, null);
    await pumpUntil(tester, () => find.byType(MoveBanner).evaluate().isEmpty, 'the banner to go');

    for (var i = 0; i < 100; i++) {
      await writes('Linus');
    }
    // Someone new asks: their initial.
    await writes('Rin');
    await shows('many', ['Rin', 'Linus', 'Grace']);

    await tapStill(tester, button);
    await pumpUntil(tester, () => store.serverId == 'home', 'Home');
    await shows('open', []);
  });
}
