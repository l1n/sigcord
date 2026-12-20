// On the device (./dev itest; see itest.dart), on a messaging-only network:
// the demo's SG_OPEN=files-blocked state (home.dart), where Signal's file
// servers fail and texts still go (lanes.dart, unreachable.dart). A picture
// we haven't loaded yet says "Can't load on this network", and keeps saying
// it calmly while the chat redraws; a text sends meanwhile; Tap to retry
// tries again without throwing, and once the file servers answer again the
// picture loads.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/jump.dart' show JumpList;
import 'package:signal_guilds/messages.dart' show ChannelView;
import 'package:signal_guilds/unreachable.dart';

import 'itest.dart';

void main() {
  initBinding();

  testWidgets('files blocked: a picture can’t load, a text sends, retry is calm', (tester) async {
    final store = await openDemo(tester);
    // The state's own text marks it set up: files blocked, #general open.
    await pumpUntil(tester, () => store.messages.any((m) => m['body'] == 'landing in an hour'), 'the files-blocked state (SG_OPEN=files-blocked)',
        timeout: const Duration(seconds: 40));
    await shot(tester, 'blocked-general');

    // A text, typed and sent, goes while the files can't.
    const text = 'texting from seat 14C';
    final field = find.descendant(of: find.byType(ChannelView), matching: find.byType(TextField)).last;
    await tester.enterText(field, text);
    await pumpFor(tester, const Duration(milliseconds: 300));
    await tester.tap(find.byTooltip('Send'));
    await pumpUntil(tester, () => store.messages.any((m) => m['body'] == text && m['sending'] == null), 'our text to be sent',
        timeout: const Duration(seconds: 30));
    await showsUp(tester, find.text(text));
    // The keyboard away, so it covers nothing.
    FocusManager.instance.primaryFocus?.unfocus();
    await shot(tester, 'blocked-text-sent');

    // #memes' GIF, from the demo's start, not loaded before: can't load here.
    await openChannel(tester, store, 'memes');
    final list = find.descendant(of: find.byType(JumpList), matching: find.byType(Scrollable)).first;
    for (var i = 0; i < 3; i++) {
      await tester.drag(list, const Offset(0, -600), warnIfMissed: false);
      await pumpFor(tester, const Duration(milliseconds: 300));
    }
    final cant = find.byType(CantLoadHere);
    await showsUp(tester, cant, timeout: const Duration(seconds: 30));
    expect(find.text('Can’t load on this network'), findsWidgets);
    expect(find.text('Tap to retry'), findsWidgets);

    // It stays a calm note while the chat redraws (a text of ours comes
    // in): no spinner, no new download each time.
    await store.send('no pictures up here');
    var gone = 0;
    final end = DateTime.now().add(const Duration(seconds: 4));
    while (DateTime.now().isBefore(end)) {
      await tester.pump(const Duration(milliseconds: 50));
      if (cant.evaluate().isEmpty) gone++;
    }
    // (A row the list rebuilds draws one frame before its answer, as a
    // loaded picture does; before the fix it was 44 frames of 80.)
    expect(gone, lessThanOrEqualTo(2), reason: 'frames without the note while the chat redrew');
    await tester.ensureVisible(cant.first);
    await pumpFor(tester, const Duration(milliseconds: 400));
    await shot(tester, 'blocked-cant-load');

    // Retry while still blocked: it asks again and settles back, calmly.
    await tester.tap(cant.first);
    await pumpFor(tester, const Duration(seconds: 6));
    expect(tester.takeException(), isNull);
    await showsUp(tester, cant, timeout: const Duration(seconds: 20));

    // The file servers answer again: retry loads it.
    await store.guild.call('demo_block_files', {'mode': 'open'});
    await tester.tap(cant.first);
    await goesAway(tester, cant, timeout: const Duration(seconds: 30));
    expect(tester.takeException(), isNull);
    await shot(tester, 'blocked-retried');
  });
}
