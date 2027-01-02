// On the device, on the demo (./dev itest; see itest.dart): videos and GIFs
// (player.dart; DESIGN.md, Videos and GIFs). In #general the demo's GIF
// (Signal's silent looping MP4) plays in place through our own player (a
// Flutter texture fed by MediaPlayer or AVPlayer), and the demo's video
// shows its first frame and length; a tap plays it full screen with its
// controls, its time moving, until paused and closed. A shared post's video
// plays from its link's card, and ours goes there by itself once the words
// have (card_video.dart). The clips have no sound, and every player here
// starts muted besides.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/card_video.dart';
import 'package:signal_guilds/image_viewer.dart' show MediaViewer;
import 'package:signal_guilds/player.dart';
import 'package:signal_guilds/steady.dart' show PictureBox;
import 'package:signal_guilds/store.dart';

import 'itest.dart';

Json? _clip(GuildStore store, {required bool gif}) =>
    store.messages.expand(store.attachmentsOf).where((a) => playsHere(a) && (a['kind'] == 'gif') == gif).firstOrNull;

void main() {
  initBinding();

  testWidgets('videos and GIFs: a GIF loops in place, a video plays full screen', (tester) async {
    PlayerController.silent = true;
    final store = await openDemo(tester);
    await openChannel(tester, store, 'general',
        ready: () => _clip(store, gif: true) != null && _clip(store, gif: false) != null, what: 'the demo’s video and GIF');

    // The GIF: our player's texture, looping, in the middle of the screen.
    final gif = find.byKey(ValueKey('gif-video-${_clip(store, gif: true)!['id']}'));
    await reveal(tester, gif);
    await Scrollable.ensureVisible(tester.element(gif), alignment: 0.5);
    await showsUp(tester, find.descendant(of: gif, matching: find.byType(Texture)), timeout: const Duration(seconds: 30));
    expect(GifHub.instance.playing, greaterThanOrEqualTo(1));
    await pumpFor(tester, const Duration(seconds: 1));
    await shot(tester, 'video-gif-inline');

    // The video: its first frame, length and ▶.
    final video = find.byKey(ValueKey('video-${_clip(store, gif: false)!['id']}'));
    await reveal(tester, video);
    await Scrollable.ensureVisible(tester.element(video), alignment: 0.5);
    await showsUp(tester, find.descendant(of: video, matching: find.text('0:04')), timeout: const Duration(seconds: 30));
    await shot(tester, 'video-poster');

    // Full screen, playing: the time moves.
    await tester.tap(video);
    await showsUp(tester, find.byType(MediaViewer));
    final controls = find.byKey(const ValueKey('viewer-video-controls'));
    await showsUp(tester, controls, timeout: const Duration(seconds: 30));
    PlayerController ctl() => tester.widget<VideoControls>(find.byType(VideoControls)).controller;
    await pumpUntil(tester, () => ctl().playing && ctl().position > const Duration(milliseconds: 600), 'the video to play', timeout: const Duration(seconds: 30));
    expect(ctl().muted, isTrue);
    expect(ctl().length.inMilliseconds, closeTo(4000, 200));
    await showsUp(tester, find.descendant(of: find.byType(MediaViewer), matching: find.byType(Texture)));
    await shot(tester, 'video-playing');

    // Paused, it stays where it was (as the native player says); closed,
    // its player goes.
    await tester.tap(find.byKey(const ValueKey('viewer-video-play')));
    await pumpUntil(tester, () => !ctl().playing, 'the video to pause');
    await pumpFor(tester, const Duration(milliseconds: 400));
    Future<int> nativeAt() async => ((await NativePlayer.state(ctl().texture!))?['position_ms'] as num).toInt();
    final at = await nativeAt();
    await pumpFor(tester, const Duration(milliseconds: 800));
    expect((await nativeAt()) - at, lessThan(50));
    expect((await NativePlayer.state(ctl().texture!))?['playing'], isFalse);
    await tester.tap(find.byKey(const ValueKey('viewer-close')));
    await goesAway(tester, find.byType(MediaViewer));
    expect(find.byType(VideoControls), findsNothing);
  });

  testWidgets('a shared post’s video is in its card, and ours follows its words', (tester) async {
    PlayerController.silent = true;
    final store = await openDemo(tester);
    Json? video(Json m) => (m['card_video'] as Map?)?.cast<String, dynamic>();
    await openChannel(tester, store, 'general', ready: () => store.messages.any((m) => video(m) != null), what: 'the demo’s shared post');
    Finder cardOf(Json v) => find.byWidgetPredicate((w) => w is CardVideo && w.msg['sent_at'] == v['sent_at']);
    final card = cardOf(store.messages.map(video).nonNulls.first);
    await reveal(tester, card);
    await showsUp(tester, find.descendant(of: card, matching: find.text('0:04')), timeout: const Duration(seconds: 30));
    await shot(tester, 'card-video');
    await tester.tap(card);
    await showsUp(tester, find.byKey(const ValueKey('viewer-video-controls')), timeout: const Duration(seconds: 30));
    await tester.tap(find.byKey(const ValueKey('viewer-close')));
    await goesAway(tester, find.byType(MediaViewer));

    // Ours, the post with the GIF (the demo's `clips::post_site` answers for
    // its site): the words first, then it's on its way, then it's there, in
    // its own shape: this card has no still, and the GIF is a square.
    final present = find.byKey(const ValueKey('jump-to-present'));
    if (present.evaluate().isNotEmpty) await tester.tap(present);
    await pumpFor(tester, const Duration(seconds: 1));
    final at = await store.guild.call('start_text', {'group': store.group, 'text': 'https://fixupx.com/owl_cam/status/1000000000000000002'});
    Json? ours() => store.messages.where((m) => m['sent_at'] == at).map(video).firstOrNull;
    await pumpUntil(tester, () => ours()?['sending'] is Map, 'our video to be on its way', timeout: const Duration(seconds: 30));
    await showsUp(tester, cardOf(ours()!));
    await shot(tester, 'card-video-sending');
    await pumpUntil(tester, () => ours() != null && ours()!['sending'] == null, 'our video to go', timeout: const Duration(seconds: 40));
    await reveal(tester, cardOf(ours()!));
    await pumpFor(tester, const Duration(seconds: 2));
    final box = tester.getSize(find.descendant(of: cardOf(ours()!), matching: find.byType(PictureBox)));
    expect(box.width, closeTo(box.height, 1));
    await shot(tester, 'card-video-gif');
  });
}
