// On the device, on the demo (./dev itest; see itest.dart): what the phone
// now does as the computer does (docs/design/shared-logic.md). A pinned
// message has Jump beside Unpin, and Jump goes to it; Cancel Event asks
// core's question (through the real sg_pure) before anything happens.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/events.dart' show showEvents;
import 'package:signal_guilds/home.dart' show HomeScreen;
import 'package:signal_guilds/messages.dart' show showPinned;

import 'itest.dart';

void main() {
  initBinding();

  testWidgets('pins have Jump; Cancel Event asks first', (tester) async {
    final store = await openDemo(tester);
    await openChannel(tester, store, 'general', ready: () => store.messages.any((m) => m['is_me'] != true && m['deleted'] != true), what: 'a message of someone else’s');
    final msg = store.messages.lastWhere((m) => m['is_me'] != true && m['deleted'] != true);
    await store.pin(msg, true);
    final home = tester.element(find.byType(HomeScreen));

    // Pinned: Jump, and Unpin (we may pin here).
    showPinned(home, store);
    await showsUp(tester, find.text('Pinned Messages'));
    await showsUp(tester, find.text('Jump'));
    expect(find.byTooltip('Unpin'), findsWidgets);
    await shot(tester, 'parity-pins');
    final server = store.serverId;
    await tester.tap(find.text('Jump').first);
    await goesAway(tester, find.text('Pinned Messages'));
    // To the message, in its own server: not Home.
    await pumpUntil(tester, () => store.serverId == server && store.group == msg['group'], 'back in #general');
    await store.pin(msg, false);

    // An event to cancel: core's question, not red, and Cancel keeps it.
    await store.guild.call('create_event', {
      'server': store.serverId,
      'name': 'Parity check',
      'description': '',
      'start': DateTime.now().add(const Duration(hours: 2)).millisecondsSinceEpoch,
      'location': 'The roof',
    });
    await store.reload();
    showEvents(home, store);
    await showsUp(tester, find.text('Parity check'));
    // iOS's page slides in from the right: there until it's still.
    await pumpFor(tester, const Duration(milliseconds: 800));
    final card = find.ancestor(of: find.text('Parity check'), matching: find.byType(Card)).first;
    await tester.tap(find.descendant(of: card, matching: find.byTooltip('Event Options')));
    await pumpFor(tester, const Duration(milliseconds: 600));
    await tester.tap(find.text('Cancel Event'));
    await showsUp(tester, find.textContaining('It stays in the list, marked cancelled'));
    await shot(tester, 'parity-cancel-event');
    await tester.tap(find.text('Cancel'));
    await pumpFor(tester, const Duration(milliseconds: 600));
    expect(store.events.firstWhere((e) => e['name'] == 'Parity check')['status'], 'scheduled');
  });
}
