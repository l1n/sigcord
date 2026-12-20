import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/calls.dart';
import 'package:signal_guilds/pure.dart';
import 'package:signal_guilds/video_reactions.dart';

void main() {
  test('Android and iPhone draw reactions into our video; the rest have no button for it', () {
    expect(drawsVideoReactions('android'), isTrue);
    expect(drawsVideoReactions('ios'), isTrue);
    for (final os in ['macos', 'linux', 'windows', 'fuchsia']) {
      expect(drawsVideoReactions(os), isFalse, reason: os);
    }
  });

  test("Twemoji's file names come from core, the stripped one tried when Twemoji stores it so", () async {
    TestWidgetsFlutterBinding.ensureInitialized();
    // Core's names (vectors/twemoji_files.json has the rest).
    expect(Pure.twemojiFiles('👍'), ['1f44d.png']);
    expect(Pure.twemojiFiles('👁️‍🗨️'), ['1f441-fe0f-200d-1f5e8-fe0f.png', '1f441-200d-1f5e8.png']);
    // Twemoji has only the second: its picture is still found.
    final png = await twemojiPng('👁️‍🗨️');
    expect(png?.sublist(1, 4), 'PNG'.codeUnits);
  });

  testWidgets('a reaction goes to the native side (Kotlin or Swift) as its Twemoji PNG', (tester) async {
    final messenger = tester.binding.defaultBinaryMessenger;
    const channel = MethodChannel('signal_guilds/calls');
    final got = <Uint8List>[];
    var sending = true;
    messenger.setMockMethodCallHandler(channel, (call) async {
      if (call.method != 'videoReaction') return null;
      got.add((call.arguments as Map)['png'] as Uint8List);
      return sending;
    });
    addTearDown(() => messenger.setMockMethodCallHandler(channel, null));

    // The reaction bar's, each a PNG (bundled from assets/twemoji).
    for (final e in ['👍', '❤️', '😂', '😮', '🎉', '👏']) {
      expect(await tester.runAsync(() => NativeCalls.videoReact(e)), isTrue, reason: e);
    }
    expect(got, hasLength(6));
    for (final png in got) {
      expect(png.take(8), [137, 80, 78, 71, 13, 10, 26, 10]);
    }
    // Our video's off: the native side says no.
    sending = false;
    expect(await tester.runAsync(() => NativeCalls.videoReact('👍')), isFalse);
    // No picture for it: never asked.
    expect(await tester.runAsync(() => NativeCalls.videoReact('not an emoji')), isFalse);
    expect(got, hasLength(7));
    // No native side at all (a desktop build): false, not an error.
    messenger.setMockMethodCallHandler(channel, null);
    expect(await tester.runAsync(() => NativeCalls.videoReact('👍')), isFalse);
  });
}
