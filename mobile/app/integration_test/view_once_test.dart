// On the device, on the demo (./dev itest; see itest.dart): view-once
// media (view_once.dart; DESIGN.md, View-once media). Grace's view-once
// photo in #general says "View photo", with no preview; one tap opens it
// full screen with nothing to save or share; closing it leaves "Viewed",
// which opens nothing. Then we send one, with the composer's View once
// toggle: ours says "Photo" and never opens, and "Viewed by …" once the
// demo's bots open it. On Android the open photo's
// window is FLAG_SECURE, so its screenshot comes out empty: that's the
// protection working.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/image_viewer.dart' show MediaViewer;
import 'package:signal_guilds/messages.dart' show ChannelView;
import 'package:signal_guilds/share_in.dart' show ShareDraft;
import 'package:signal_guilds/store.dart';
import 'package:signal_guilds/view_once.dart';

import 'itest.dart';

Json? _once(GuildStore store) => store.messages.where((m) => m['view_once'] == true && m['is_me'] != true).firstOrNull;

void main() {
  initBinding();

  testWidgets('view-once: a photo opens once, with no save or share, then reads Viewed', (tester) async {
    final store = await openDemo(tester);
    await openChannel(tester, store, 'general', ready: () => _once(store) != null, what: 'Grace’s view-once photo');
    expect((_once(store)!['once'] as Map)['state'], 'unopened');

    // In the middle of the screen, clear of "Jump to present".
    final bubble = find.byKey(const ValueKey('view-once-unopened'));
    await reveal(tester, bubble);
    await Scrollable.ensureVisible(tester.element(bubble), alignment: 0.5);
    await pumpFor(tester, const Duration(milliseconds: 500));
    expect(find.text('View photo'), findsOneWidget);
    await shot(tester, 'viewonce-unopened');

    await tester.tap(find.text('View photo'));
    final viewer = find.byType(MediaViewer);
    await showsUp(tester, viewer, timeout: const Duration(seconds: 30));
    await showsUp(tester, find.byType(Image));
    for (final k in ['viewer-save', 'viewer-share', 'viewer-goto', 'viewer-link']) {
      expect(find.byKey(ValueKey(k)), findsNothing, reason: k);
    }
    expect(find.byType(ViewOnceScreen), findsOneWidget);
    await shot(tester, 'viewonce-open');

    await tester.tap(find.byKey(const ValueKey('viewer-close')));
    await goesAway(tester, viewer);
    await pumpUntil(tester, () => (_once(store)?['once'] as Map?)?['state'] == 'viewed', 'the message to be viewed');
    await showsUp(tester, find.text('Viewed'));
    await shot(tester, 'viewonce-viewed');

    // Viewed: tapping it opens nothing.
    await tester.tap(find.text('Viewed'), warnIfMissed: false);
    await pumpFor(tester, const Duration(seconds: 1));
    expect(viewer, findsNothing);
    expect(tester.takeException(), isNull);

    // Ours: a picture staged in the composer (as a share is), View once
    // switched on, sent. It reads "Photo" and opens nothing.
    final pic = await testPicture('itest-once.png', '1f989');
    store.shareDraft = ShareDraft(group: store.group!, text: '', files: [pic]);
    await openChannel(tester, store, 'general');
    final toggle = find.byTooltip('View once: off');
    await showsUp(tester, toggle);
    await tester.tap(toggle);
    await showsUp(tester, find.byTooltip('View once: on'));
    await tester.tap(find.descendant(of: find.byType(ChannelView), matching: find.byTooltip('Send')).last);
    Json? ours() => store.messages.where((m) => m['view_once'] == true && m['is_me'] == true && m['sending'] == null).lastOrNull;
    await pumpUntil(tester, () => (ours()?['once'] as Map?)?['state'] == 'sent', 'our view-once to be sent', timeout: const Duration(seconds: 30));
    final sent = find.byKey(const ValueKey('view-once-sent'));
    await reveal(tester, sent);
    await Scrollable.ensureVisible(tester.element(sent.last), alignment: 0.5);
    await pumpFor(tester, const Duration(milliseconds: 500));
    expect(find.descendant(of: sent.last, matching: find.text('Photo')), findsOneWidget);
    await shot(tester, 'viewonce-sent');
    await tester.tap(sent.last, warnIfMissed: false);
    await pumpFor(tester, const Duration(seconds: 1));
    expect(viewer, findsNothing);

    // The demo's Ada and Grace open it: their viewed receipts come back,
    // and it says who viewed it (viewed.dart; DESIGN.md, Viewed receipts).
    await pumpUntil(tester, () => ours()?['viewed'] is Map, 'our view-once to be viewed', timeout: const Duration(seconds: 40));
    await reveal(tester, sent);
    await Scrollable.ensureVisible(tester.element(sent.last), alignment: 0.5);
    await showsUp(tester, find.textContaining('Viewed by'));
    await shot(tester, 'viewonce-sent-viewed');
  });
}
