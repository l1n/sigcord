// On the device, on the demo (./dev itest; see itest.dart): the rules the
// phone used to decide for itself now come from core through the device's
// own library (guild-ffi's sg_pure): a channel's notification rows are
// core's, and their pages its mute lengths and levels (notify_menu),
// and its limits and Verify's words are core's (limits, challenge). The
// widget tests check the same on the host's library; this checks the
// library built for the phone has them.

import 'package:flutter/widgets.dart' show ModalRoute;
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/home.dart' show HomeScreen;
import 'package:signal_guilds/notify_menu.dart' show channelPlace, showNotifyMenu;
import 'package:signal_guilds/pure.dart';

import 'itest.dart';

void main() {
  initBinding();

  testWidgets('a channel’s notification sheet draws core’s levels and lengths', (tester) async {
    final store = await openDemo(tester);
    final ch = store.channel ?? store.allChannels.first;
    final ctx = tester.element(find.byType(HomeScreen));
    // ignore: unawaited_futures (the sheet stays up while we look)
    showNotifyMenu(ctx, store, target: ch['group'] as String, place: channelPlace(store, ch));
    await showsUp(tester, find.text('Notification Settings'));
    expect(find.text('Mute Channel'), findsOneWidget, reason: 'core’s row, Discord’s casing');
    await shot(tester, 'core-words-notify-sheet');
    await tester.tap(find.text('Notification Settings'));
    await showsUp(tester, find.text('Only @mentions'));
    for (final l in ['All Messages', 'Only @mentions', 'Nothing']) {
      expect(find.text(l), findsOneWidget, reason: 'core’s level $l');
    }
    await tester.tapAt(const Offset(10, 10));
    await pumpFor(tester, const Duration(milliseconds: 500));
    // ignore: unawaited_futures (the sheet stays up while we look)
    showNotifyMenu(ctx, store, target: ch['group'] as String, place: channelPlace(store, ch));
    await showsUp(tester, find.text('Mute Channel'));
    // Built isn't up: the sheet slides in from below the screen, and a tap
    // before it's there lands on nothing (no shot waits here, as above).
    await pumpUntil(tester, () => ModalRoute.of(tester.element(find.text('Mute Channel')))!.animation!.isCompleted, 'the sheet up');
    await tester.tap(find.text('Mute Channel'));
    // Its mute lengths, core's.
    await showsUp(tester, find.text('For 3 Hours'));
    for (final m in ['For 15 Minutes', 'For 1 Hour', 'For 8 Hours', 'For 24 Hours', 'Until I turn it back on']) {
      expect(find.text(m), findsOneWidget, reason: 'core’s length $m');
    }

    // The device's library answers the methods added with them.
    expect(Pure.limits['poll_max_options'], 10);
    expect(Pure.verifyAnswered(2), 'Done. Your 2 messages are going again.');
    expect(Pure.timeoutChoices().map((c) => c['label']), contains('1 Week'));
    // And this round's: the composer's held words, Signal's timer order,
    // the file types and the limits the phone alone kept.
    expect(Pure.slowmodeNote(30, 0, true)!['text'], "Slowmode is enabled, but you're exempt");
    expect(Pure.timeoutGate(DateTime.now().add(const Duration(hours: 1)).millisecondsSinceEpoch, 'Owls')['body'], contains('Owls'));
    expect(Pure.disappearingChoices(null).map((c) => c['label']).take(3), ['Off', '4 weeks', '1 week']);
    expect(Pure.typeOfName('clip.m4v'), 'video/mp4');
    expect([Pure.limits['rules'], Pure.limits['nickname'], Pure.limits['custom_status'], Pure.limits['message_page']], [25, 32, 128, 200]);
    expect(Pure.notifyMenu({'kind': 'text'}, level: 'default', muted: true).first['label'], 'Unmute Channel');
    await tester.tapAt(const Offset(10, 10));
    await pumpFor(tester, const Duration(milliseconds: 500));
  });

  testWidgets('core’s composer hint, menu words, rule length and midnight', (tester) async {
    final store = await openDemo(tester);
    await openChannel(tester, store, 'general');
    // The box's hint, as the computer's: "Message #general".
    await showsUp(tester, find.text('Message #general'));
    await shot(tester, 'core-words-composer');
    // The device's library answers this round's methods.
    expect(Pure.composerPlaceholder('dm', 'Ada'), 'Message @Ada');
    expect(Pure.composerPlaceholder('thread', 'Movie night'), 'Message Movie night');
    expect(Pure.appWords['mark_read'], 'Mark As Read');
    expect(Pure.appWords['leave_server'], 'Leave Server');
    expect(Pure.limits['rule_chars'], 300);
    // Today's custom status ends after now, within a day and an hour
    // (midnight with the offset there, from the phone's own clock).
    final now = DateTime.now();
    final today = Pure.statusClearAt(0, now: now)!;
    expect(today, greaterThan(now.millisecondsSinceEpoch));
    expect(today - now.millisecondsSinceEpoch, lessThanOrEqualTo(25 * 3600 * 1000));
    expect(DateTime.fromMillisecondsSinceEpoch(today).hour, 0, reason: 'local midnight');
  });
}
