// On the device, on the demo (./dev itest; see itest.dart): a notification
// profile made from our own status's sheet, filled and scheduled on its
// page, turned on, and said so by our name; Family's group call, which it
// doesn't let through, never shows, and rings once it's off. The rules are
// core's (guild_core::notify_profiles), by this device's own clock.
// test/notify_profiles_test.dart checks the screens on the host.

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/home.dart' show HomeScreen;
import 'package:signal_guilds/notify_profiles.dart';
import 'package:signal_guilds/profiles.dart' show showMyStatus;
import 'package:signal_guilds/store.dart' show Json;
import 'package:signal_guilds/trays.dart';

import 'itest.dart';

void main() {
  initBinding();

  testWidgets('a notification profile, made, filled, scheduled and on', (tester) async {
    final store = await openDemo(tester);
    BuildContext ctx() => tester.element(find.byType(HomeScreen));
    Finder key(String k) => find.byKey(ValueKey(k));

    unawaited(showMyStatus(ctx(), store));
    await showsUp(tester, key('notify-profiles'));
    await shot(tester, 'profiles-status');
    await tapStill(tester, key('notify-profiles'));
    await showsUp(tester, key('profile-Sleep'));
    await tapStill(tester, key('profile-new'));
    await showsUp(tester, key('profile-name'));
    await pumpFor(tester, const Duration(milliseconds: 800));
    await shot(tester, 'profiles-new');
    await tapStill(tester, key('profile-suggested-Work'));
    await pumpFor(tester, const Duration(milliseconds: 300));
    await tapStill(tester, key('profile-save'));
    await showsUp(tester, key('profile-allow'));

    await tapStill(tester, key('profile-allow'));
    await tapStill(tester, key('place-Night Owls'));
    await tester.enterText(key('profile-search'), 'linus');
    await goesAway(tester, key('place-Night Owls'));
    await tapStill(tester, key('place-Linus'));
    await pumpFor(tester, const Duration(milliseconds: 500));
    await shot(tester, 'profiles-places');
    Navigator.pop(tester.element(key('profile-search')));
    await showsUp(tester, key('allowed-Linus'));
    // Calls only from them.
    await tapStill(tester, key('profile-calls'));
    await pumpFor(tester, const Duration(milliseconds: 300));
    await tester.ensureVisible(key('profile-automatic'));
    await tapStill(tester, key('profile-automatic'));
    await showsUp(tester, key('profile-start'));
    await pumpFor(tester, const Duration(milliseconds: 500));
    await shot(tester, 'profiles-page');
    await tester.scrollUntilVisible(key('profile-delete'), 200, scrollable: find.byType(Scrollable).last);
    await shot(tester, 'profiles-page-end');
    // Off its schedule again, or whether it's on would be the clock's.
    await tester.ensureVisible(key('profile-automatic'));
    await tapStill(tester, key('profile-automatic'));
    await pumpFor(tester, const Duration(milliseconds: 300));
    Navigator.pop(tester.element(key('profile-automatic')));
    await pumpFor(tester, const Duration(milliseconds: 600));

    unawaited(showNotifyProfiles(ctx(), store));
    await tapStill(tester, key('profile-times-Work'));
    await showsUp(tester, find.text('For 1 hour'));
    await shot(tester, 'profiles-sheet');
    await tapStill(tester, find.text('For 1 hour'));
    await pumpUntil(tester, () => store.notifyProfiles.on?['name'] == 'Work', 'Work on');
    Navigator.pop(tester.element(key('profile-Work')));
    await pumpFor(tester, const Duration(milliseconds: 600));
    tester.state<TraysState>(find.byType(Trays)).openDrawer();
    await showsUp(tester, key('profile-sign').hitTestable());
    await pumpFor(tester, const Duration(milliseconds: 500));
    await shot(tester, 'profiles-sign');

    // Family's call, while it's on and after.
    final home = await store.guild.call('channels', {'server': 'home'}) as Json;
    final chats = [for (final c in (home['categories'] as List).cast<Json>()) ...(c['channels'] as List).cast<Json>()];
    final family = chats.firstWhere((c) => c['name'] == 'Family')['group'] as String;
    final linus = (await store.notifyProfiles.places((await store.notifyProfiles.list())['rows'][0]['id'] as String, 'linus')).map((a) => (a['place'] as Json)['peer']).whereType<String>().first;
    await store.guild.call('demo_call_group_ring', {'group': family, 'who': linus});
    await pumpFor(tester, const Duration(seconds: 3));
    expect(store.calls.groupRing, isNull, reason: 'held back');
    await store.notifyProfiles.press({'op': 'off'});
    await store.guild.call('demo_call_group_ring', {'group': family, 'who': linus});
    await pumpUntil(tester, () => store.calls.groupRing != null, 'Family’s ring, the profile off');
    await store.calls.declineRing();
    await pumpFor(tester, const Duration(seconds: 1));
  });
}
