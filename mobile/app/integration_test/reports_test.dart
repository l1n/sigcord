// On the device, on the demo (./dev itest; see itest.dart): reporting
// (reports.dart; DESIGN.md, Reporting). Linus's message in #general,
// reported from its sheet: the form, the text for a report about a child,
// and the report going to Night Owls' other moderator (Ada). Then Reports
// in the server menu, with Grace's two demo reports, one dismissed. Then
// Linus's message request (the demo's extras): Report spam, which the demo
// hands to its mock network. Nothing reaches Signal: the demo has none.

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/admin.dart' show showServerMenu;
import 'package:signal_guilds/home.dart' show HomeScreen;
import 'package:signal_guilds/messages.dart' show MessageTile;
import 'package:signal_guilds/store.dart';

import 'itest.dart';

/// A point inside [f] that a tap there would reach.
Offset openSpot(WidgetTester tester, Finder f) {
  final box = tester.renderObject(f);
  final r = tester.getRect(f);
  for (final dy in [0.2, 0.5, 0.8, 0.1, 0.9]) {
    for (final dx in [0.3, 0.6, 0.15, 0.85]) {
      final p = Offset(r.left + r.width * dx, r.top + r.height * dy);
      if (tester.hitTestOnBinding(p).path.any((e) => e.target == box)) return p;
    }
  }
  throw TestFailure('every spot of $f is covered');
}

void main() {
  initBinding();

  testWidgets('report a message, the moderators’ Reports, and Report spam on a request', (tester) async {
    final store = await openDemo(tester);
    final owls = store.servers.firstWhere((s) => s['name'] == 'Night Owls');
    await store.selectServer(owls['id'] as String);
    bool linus(Json m) => m['author_name'] == 'Linus' && m['deleted'] != true;
    await openChannel(tester, store, 'general', ready: () => store.messages.any(linus), what: 'Linus’s message');

    // Linus's message: its sheet's Report message.
    final tile = find.byWidgetPredicate((w) => w is MessageTile && linus(w.msg));
    await reveal(tester, tile);
    // A spot of it that's not under the chat's floating pills.
    await tester.longPressAt(openSpot(tester, tile.first));
    await pumpFor(tester, const Duration(milliseconds: 800));
    final item = find.byKey(const ValueKey('report-message'));
    await tester.scrollUntilVisible(item, 200, scrollable: find.byType(Scrollable).last);
    await shot(tester, 'report-sheet');
    await tester.tap(item);
    await showsUp(tester, find.text('WHY ARE YOU REPORTING THIS?'));
    await shot(tester, 'report-form');
    await tester.tap(find.text('Sexual content involving a minor'));
    await showsUp(tester, find.byKey(const ValueKey('report-help')));
    expect(find.textContaining('report.cybertip.org'), findsOneWidget);
    await shot(tester, 'report-minor-safety');
    await tester.tap(find.text('Spam or scam'));
    await tester.enterText(find.byKey(const ValueKey('report-note')), 'Every night!');
    FocusManager.instance.primaryFocus?.unfocus();
    await pumpFor(tester, const Duration(milliseconds: 400));
    await tester.ensureVisible(find.byKey(const ValueKey('report-send')));
    await pumpFor(tester, const Duration(milliseconds: 300));
    await tester.tap(find.byKey(const ValueKey('report-send')));
    // The answer shows as a snack bar (home.dart).
    await showsUp(tester, find.textContaining('Sent to 1 of Night Owls'));
    await shot(tester, 'report-sent');

    // Reports, from the server menu: the demo's two from Grace.
    unawaited(showServerMenu(tester.element(find.byType(HomeScreen)), store));
    final menuItem = find.byKey(const ValueKey('menu-reports'));
    await showsUp(tester, menuItem);
    await tester.scrollUntilVisible(menuItem, 200, scrollable: find.byType(Scrollable).last);
    await shot(tester, 'report-server-menu');
    await tester.tap(menuItem);
    await showsUp(tester, find.text('Reported by Grace'));
    await shot(tester, 'reports');
    final dismiss = find.byWidgetPredicate((w) => w.key is ValueKey<String> && (w.key as ValueKey<String>).value.startsWith('dismissed-'));
    await tester.tap(dismiss.first);
    await showsUp(tester, find.textContaining('Dismissed by'));
    await shot(tester, 'reports-dismissed');
    await tester.pageBack();
    await pumpFor(tester, const Duration(milliseconds: 600));

    // Linus's request, under Signal: Report spam.
    await store.selectServer('home');
    await pumpUntil(tester, () => store.allChannels.any((c) => c['request'] == true && c['name'] == 'Linus'), 'Linus’s request');
    await store.selectChannel(store.allChannels.firstWhere((c) => c['request'] == true && c['name'] == 'Linus'));
    final spam = find.byKey(const ValueKey('request-spam'));
    await showsUp(tester, spam);
    await tester.tap(spam);
    await showsUp(tester, find.text('Report Linus as spam?'));
    expect(find.textContaining('never what was said'), findsOneWidget);
    await shot(tester, 'report-spam');
    await tester.tap(find.byKey(const ValueKey('spam-report')));
    await showsUp(tester, find.text('Reported as spam'));
    await shot(tester, 'report-spam-sent');
  });
}
