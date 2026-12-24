// On the device, on the demo (./dev itest; see itest.dart): a GIF's Save
// in its message's sheet (into the favourites, core's save_gifs) and in
// the viewer (into Photos, moving; ./dev itest allows adding to Photos on
// iOS); and a call ringing in the app (calls.dart, call_ui.dart): Ada's
// 1:1 call and Linus ringing the Family group, each with its screen, the
// ringtone wanted (core's `alerting`) and one notice key for the ring
// (core's `ring_notice`), gone with Decline. PhoneUITests (./dev itest ios
// phone) has Save with Photos refused, through iOS's own share sheet.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/image_viewer.dart' show MediaViewer, MediaViewerState;
import 'package:signal_guilds/messages.dart' show MessageTile;
import 'package:signal_guilds/store.dart';

import 'itest.dart';

/// The red button (its label under it isn't the button).
Finder decline() => find.ancestor(of: find.byIcon(Icons.call_end_rounded), matching: find.byType(InkWell)).last;

bool gifOf(Json m) => ((m['attachments'] as List?) ?? const []).any((a) => (a as Map)['content_type'] == 'image/gif');

void main() {
  initBinding();

  testWidgets('a GIF saves to the favourites from its sheet, and to Photos from the viewer', (tester) async {
    final store = await openDemo(tester);
    await openChannel(tester, store, 'memes', ready: () => store.messages.any(gifOf), what: 'Grace’s GIF');
    final msg = store.messages.lastWhere(gifOf);
    final tile = find.byWidgetPredicate((w) => w is MessageTile && w.msg['sent_at'] == msg['sent_at'] && w.msg['author'] == msg['author']);
    await reveal(tester, tile);
    final before = ((await store.guild.call('gifs')) as List).length;
    await tester.longPress(tile.first);
    final save = find.byKey(const ValueKey('save-gif-0'));
    await showsUp(tester, save);
    await shot(tester, 'gif-sheet-save');
    await tester.tap(save);
    await goesAway(tester, save);
    await pumpUntil(tester, () => find.text('Saved to your favourite GIFs.').evaluate().isNotEmpty, 'the saved notice');
    expect(((await store.guild.call('gifs')) as List).length, before + 1);
    await shot(tester, 'gif-saved-favourite');

    // The viewer: Save puts the GIF file itself into Photos.
    final pic = find.descendant(of: tile, matching: find.byWidgetPredicate((w) => w is Semantics && (w.properties.label ?? '').startsWith('Image ')));
    await showsUp(tester, pic);
    await tester.tap(pic.first);
    final viewer = find.byType(MediaViewer);
    await showsUp(tester, viewer);
    final v = tester.state<MediaViewerState>(viewer);
    final button = find.byKey(const ValueKey('viewer-save'));
    await pumpUntil(tester, () => tester.widget<TextButton>(button).onPressed != null, 'Save to be ready');
    await tester.tap(button);
    await pumpUntil(tester, () => v.note != null, 'a note after Save', timeout: const Duration(seconds: 30));
    expect(v.note, platform() == 'ios' ? 'Saved to Photos' : 'Saved to Pictures/sigcord');
    await shot(tester, 'gif-viewer-saved');
    await tester.tap(find.byKey(const ValueKey('viewer-close')));
    await goesAway(tester, viewer);
  });

  testWidgets('a 1:1 call and a group’s ring ring in the app, once each, until Decline', (tester) async {
    final store = await openDemo(tester);
    await openChannel(tester, store, 'general');
    final ada = store.memberList.firstWhere((m) => m['name'] == 'Ada')['aci'] as String;
    final linus = store.memberList.firstWhere((m) => m['name'] == 'Linus')['aci'] as String;

    await store.guild.call('demo_call_ring', {'peer': ada});
    await pumpUntil(tester, () => store.calls.ringingUs, 'Ada ringing us');
    await showsUp(tester, find.text('Accept'));
    expect(store.calls.alerting, isTrue, reason: 'the ringtone is wanted');
    expect(store.calls.ringNotice, 'incoming');
    final key = store.calls.ringNoticeKey?.key;
    expect(key, isNotNull);
    await shot(tester, 'ring-incoming');
    // Ringing on: the same key throughout (one notice for the ring).
    await pumpFor(tester, const Duration(seconds: 3));
    expect(store.calls.ringNoticeKey?.key, key);
    await tester.tap(decline());
    await pumpUntil(tester, () => !store.calls.ringingUs && !store.calls.alerting, 'the ring over after Decline');
    await goesAway(tester, find.text('Accept'));
    expect(store.calls.ringNotice, isNull);
    await shot(tester, 'ring-declined');

    // Linus rings the Family group.
    await store.selectServer('home');
    await pumpFor(tester, const Duration(milliseconds: 600));
    final family = store.allChannels.firstWhere((c) => c['name'] == 'Family');
    await store.guild.call('demo_call_group_ring', {'group': family['group'], 'who': linus});
    await pumpUntil(tester, () => store.calls.groupRing != null, 'the Family ring');
    await showsUp(tester, find.text('Join'));
    expect(store.calls.alerting, isTrue);
    expect(store.calls.ringNotice, 'ring');
    await pumpFor(tester, const Duration(seconds: 2));
    await shot(tester, 'ring-group');
    await tester.tap(decline());
    await pumpUntil(tester, () => store.calls.groupRing == null && !store.calls.alerting, 'the group ring over after Decline');
    await shot(tester, 'ring-group-declined');
  });
}
