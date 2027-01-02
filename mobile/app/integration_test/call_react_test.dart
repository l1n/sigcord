// On the device, on the demo (./dev itest; see itest.dart): reactions drawn
// into our own video in a 1:1 call (video_reactions.dart; VideoReactions.kt
// on Android, VideoReactions.swift on iPhone). Ada's demo call has no real
// camera: our video is a test pattern drawn natively, which goes through
// the same drawing as the camera's frames (Video.kt's LocalVideo, the
// demo's pattern in Swift). Without our video React rests and says why, in
// core's words; with it, a reaction from the bar floats up our preview.
// No real camera, microphone or speaker is used.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/call_ui.dart' show CallScreen;
import 'package:signal_guilds/emoji.dart' show EmojiText;
import 'package:signal_guilds/emoji_use.dart' show quickReactionsOf;
import 'package:signal_guilds/video.dart' show VideoView;

import 'itest.dart';

/// A call button (its circle), by the words under it.
Finder roundButton(String label) =>
    find.descendant(of: find.ancestor(of: find.text(label), matching: find.byType(Column)).first, matching: find.byType(InkWell));

void main() {
  initBinding();

  testWidgets('a 1:1 call: a reaction drawn into our video', (tester) async {
    final store = await openDemo(tester);
    final calls = store.calls;

    // Ada's chat, and its Call Ada.
    final ada = (await store.contacts()).firstWhere((c) => c['name'] == 'Ada')['aci'] as String;
    await store.openDm(ada);
    await pumpUntil(tester, () => store.channel?['peer'] == ada, 'Ada’s chat');
    await pumpFor(tester, const Duration(milliseconds: 600));
    await tapStill(tester, find.byTooltip('Call Ada'));
    await showsUp(tester, find.byType(CallScreen));
    await pumpUntil(tester, () => calls.phase == 'connected', 'Ada to answer', timeout: const Duration(seconds: 30));
    await pumpFor(tester, const Duration(milliseconds: 800));

    // No video of ours: React rests, and a tap says why (core's words).
    expect(calls.canVideoReact, isTrue);
    final hint = calls.videoReactHint;
    expect(hint, 'Turn on your camera to send reactions.');
    await tapStill(tester, roundButton('React'));
    // The app's notice (a snack bar), over the call.
    await showsUp(tester, find.text(hint!).hitTestable());
    await shot(tester, 'call-react-resting');

    // Our video (the demo's pattern): React works.
    await tapStill(tester, roundButton('Camera'));
    await pumpUntil(tester, () => calls.sendingVideo, 'our video on');
    await showsUp(tester, find.descendant(of: find.byType(CallScreen), matching: find.byType(VideoView)));
    await pumpUntil(tester, () => calls.videoReactHint == null, 'React ready');
    await pumpFor(tester, const Duration(seconds: 2));
    await shot(tester, 'call-video-on');
    await tapStill(tester, roundButton('React'));
    final bar = quickReactionsOf(store).call;
    expect(bar, isNotEmpty);
    final party = bar.contains('🎉') ? '🎉' : bar.first;
    // The bar's emoji, each in its InkResponse.
    final pick = find.ancestor(
        of: find.descendant(of: find.byType(CallScreen), matching: find.byWidgetPredicate((w) => w is EmojiText && w.text == party)),
        matching: find.byType(InkResponse));
    await showsUp(tester, pick);
    await shot(tester, 'call-react-bar');
    await tapStill(tester, pick.first);
    // Rising through our preview for 2.5 s.
    await pumpFor(tester, const Duration(milliseconds: 500));
    await shot(tester, 'call-react-rising');
    await pumpFor(tester, const Duration(milliseconds: 300));
    expect(find.text('That reaction couldn\'t be shown.'), findsNothing, reason: 'drawn: the native side took it');
    // Straight through the controller too: the native side answers true
    // only while it draws into our video.
    await calls.videoReact('❤️');
    await pumpFor(tester, const Duration(milliseconds: 700));
    await shot(tester, 'call-react-two');

    // Our video off: resting again, and the native side says no.
    await tapStill(tester, roundButton('Camera'));
    await pumpUntil(tester, () => !calls.sendingVideo, 'our video off');
    expect(calls.videoReactHint, hint);
    await expectLater(calls.videoReact('👍'), throwsA(anything));

    // Hang Up.
    await tapStill(tester, roundButton('Hang Up'));
    await pumpUntil(tester, () => !calls.inDirect || calls.phase == 'ended', 'the call over');
  });
}
