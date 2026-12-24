// On the device, on the demo (./dev itest; see itest.dart): our call links
// (call_links.dart, call_requests.dart). The list with a link in each state;
// one renamed, changed and deleted; and two people asking to join a call on
// another. The demo has its own make-believe call server: nothing reaches
// Signal's.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/call_links.dart';
import 'package:signal_guilds/home.dart' show HomeScreen;

import 'itest.dart';

void main() {
  initBinding();

  testWidgets('a call link renamed, changed and deleted; people let in, refused and removed', (tester) async {
    final store = await openDemo(tester);
    BuildContext home() => tester.element(find.byType(HomeScreen));
    final links = linksOf(store);

    showCallLinks(home(), store);
    await showsUp(tester, find.text('Board meeting'));
    await shot(tester, 'call-links');
    await tapStill(tester, find.text('Open house'));
    await showsUp(tester, find.text('Require admin approval'));
    await shot(tester, 'call-link');
    await tapStill(tester, find.byTooltip('Rename'));
    await showsUp(tester, find.text('Save'));
    // The keyboard comes up first: text entered before was replaced by the
    // old name on Android.
    await pumpFor(tester, const Duration(milliseconds: 600));
    await tester.enterText(find.widgetWithText(TextField, 'Call name'), 'Chess club');
    await shot(tester, 'call-link-rename');
    await tapStill(tester, find.text('Save'));
    await goesAway(tester, find.text('Save'));
    await showsUp(tester, find.text('Chess club'));
    await tapStill(tester, find.byType(Switch));
    await showsUp(tester, find.text('An admin lets each person in'));
    await tapStill(tester, find.text('Delete link'));
    await showsUp(tester, find.text('Delete call link?'));
    await shot(tester, 'call-link-delete');
    await tapStill(tester, find.text('Delete'));
    await goesAway(tester, find.text('Chess club'));
    await tapStill(tester, find.text('Reading group'));
    await showsUp(tester, find.textContaining('admin key is lost'));
    await shot(tester, 'call-link-lost');
    expect(find.text('Delete link'), findsNothing);
    Navigator.of(home()).popUntil((r) => r.isFirst);
    await goesAway(tester, find.text('Remove from the list'));

    // Ours: two ask.
    final board = (await links.list()).firstWhere((l) => l['title'] == 'Board meeting');
    showCallLink(home(), store, board['link'] as String, view: board);
    await tapStill(tester, find.text('Join call'));
    await showsUp(tester, find.text('2 people would like to join'));
    await shot(tester, 'call-link-asking');
    final asking = store.calls.requests;
    await tapStill(tester, find.text('Refuse').first);
    await pumpUntil(tester, () => store.calls.requests.length == 1, 'one refused');
    await tapStill(tester, find.text('Let in'));
    await pumpUntil(tester, () => store.calls.people.length == 1, 'the other let in');
    expect(store.calls.people.single['aci'], asking[1]);
    await tapStill(tester, find.text(store.nameOf(asking[1])));
    await showsUp(tester, find.text('Block from call'));
    await shot(tester, 'call-link-remove');
    await tapStill(tester, find.widgetWithText(FilledButton, 'Remove'));
    await pumpUntil(tester, () => store.calls.people.isEmpty, 'them removed');
    await tapStill(tester, find.byIcon(Icons.call_end_rounded));
    await pumpUntil(tester, () => !store.calls.active, 'the call left');
    await goesAway(tester, find.text('End-to-end encrypted'));
  });
}
