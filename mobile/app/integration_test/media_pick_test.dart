// On the device, on the demo (./dev itest; see itest.dart), through the
// system's own photo picker: a picture (JPEG) and a video (MP4) that
// scripts/itest-pick.sh puts in the photo library ("SGITEST media") and
// chooses in the picker the app opened ("SGITEST pick photo"), by XCUITest
// on iOS and uiautomator on Android; Flutter's tests can't reach another
// process's UI. A photo story with its caption and a video story, to My
// Story (lib/stories/story_composer.dart); a sticker pack made from the
// picture, its background removed by core's model, with an emoji, then
// published and opened (sticker_maker.dart); and a plain group's photo
// (plain_group.dart).

import 'dart:io';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/expressions.dart' show ExpressionPanel;
import 'package:signal_guilds/plain_group.dart' show GroupSettingsScreen, showGroupSettings;
import 'package:signal_guilds/home.dart' show HomeScreen;
import 'package:signal_guilds/pure.dart';
import 'package:signal_guilds/sticker_pack.dart' show StickerPackSheet;
import 'package:signal_guilds/stories/stories_model.dart';
import 'package:signal_guilds/stories/stories_screen.dart' show StoriesScreen;
import 'package:signal_guilds/stories/story_composer.dart';
import 'package:signal_guilds/stories/story_viewer.dart' show StoryViewer;
import 'package:signal_guilds/trays.dart';

import 'itest.dart';

/// Has ./dev itest choose in the picker the app just opened.
void askPick(String what) {
  // ignore: avoid_print (the line ./dev itest reads)
  print('SGITEST pick $what');
}

/// The first pick on iOS builds the XCUITest bundle first.
const pickWait = Duration(minutes: 4);

bool _media = false;

/// Our picture and video in the photo library, once a run: ./dev itest
/// adds them, then puts this file in our temp folder.
Future<void> putMedia(WidgetTester tester) async {
  if (_media) return;
  _media = true;
  final done = File('${Directory.systemTemp.path}/sg-itest-media');
  if (done.existsSync()) done.deleteSync();
  // ignore: avoid_print (the line ./dev itest reads)
  print('SGITEST media');
  await pumpUntil(tester, done.existsSync, 'our picture and video in the photo library', timeout: const Duration(seconds: 60));
}

void main() {
  initBinding();

  testWidgets('stories from the photo library: a photo with its caption, then a video', (tester) async {
    final store = await openDemo(tester);
    await putMedia(tester);
    final model = StoriesModel.of(store);
    await pumpUntil(tester, () => model.loaded, 'the stories');

    // The rail's Stories, in the channel panel.
    tester.state<TraysState>(find.byType(Trays)).openDrawer();
    await pumpFor(tester, const Duration(milliseconds: 600));
    final open = find.byKey(const ValueKey('open-stories'));
    await showsUp(tester, open);
    await tester.ensureVisible(open);
    await pumpFor(tester, const Duration(milliseconds: 300));
    await tapStill(tester, open);
    await showsUp(tester, find.byType(StoriesScreen));

    Future<StoryComposerState> compose(String what) async {
      await tapStill(tester, find.byKey(const ValueKey('stories-add')));
      await showsUp(tester, find.byType(StoryComposer));
      // iOS's page slides in from the right: there until it's still.
      await pumpFor(tester, const Duration(milliseconds: 800));
      final c = tester.state<StoryComposerState>(find.byType(StoryComposer));
      await pumpUntil(tester, () => c.destinations.isNotEmpty && c.to.isNotEmpty, 'My Story to send to');
      await tapStill(tester, find.byKey(const ValueKey('story-pick-file')));
      askPick(what);
      await pumpUntil(tester, () => c.file != null && !c.choosing, 'the $what from the picker', timeout: pickWait);
      expect(c.file!.size, greaterThan(0));
      // Ours, not another in the library: Android's picker hands back a
      // copy under its own name, so go by the picture (720 px square) or
      // the clip (4 s, below).
      if (what == 'photo') {
        final img = await tester.runAsync(() async => decodeImageFromList(await File(c.file!.path).readAsBytes()));
        expect([img!.width, img.height], [720, 720], reason: 'our picture');
      }
      return c;
    }

    // A photo, with a caption.
    var c = await compose('photo');
    expect(c.file!.mime, startsWith('image/'));
    final composer = find.byType(StoryComposer);
    await showsUp(tester, find.descendant(of: composer, matching: find.byType(Image)));
    await tester.enterText(find.byKey(const ValueKey('story-caption')), 'owl at dusk');
    await pumpFor(tester, const Duration(milliseconds: 400));
    await shot(tester, 'story-photo');
    final before = model.mine.length;
    await tapStill(tester, find.byKey(const ValueKey('story-send')));
    await goesAway(tester, composer, timeout: const Duration(seconds: 60));
    await pumpUntil(tester, () => model.mine.any((s) => storyCaption(s) == 'owl at dusk' && storyFile(s) != null), 'our photo story');
    final photo = model.mine.firstWhere((s) => storyCaption(s) == 'owl at dusk');
    expect(storyFile(photo)!['content_type'], startsWith('image/'));
    expect(model.mine.length, before + 1);

    // A video: its kind and length shown ("Video · 0:04", core's words,
    // the same on each phone and the computer), never the file's name,
    // which Android's picker makes its media id; no caption.
    c = await compose('video');
    expect(c.file!.mime, startsWith('video/'));
    await pumpUntil(tester, () => c.videoLength != null, 'the video’s length');
    expect(c.videoLength!.inMilliseconds, closeTo(4000, 300));
    expect(c.tooLong, isFalse);
    final label = Pure.storyFileLabel(video: true, length: c.videoLength);
    expect(label, 'Video · ${Pure.storyVideo(c.videoLength!).length}');
    await showsUp(tester, find.descendant(of: composer, matching: find.text(label)));
    expect(find.descendant(of: composer, matching: find.textContaining(c.file!.name)), findsNothing, reason: 'not its name (${c.file!.name})');
    expect(find.byKey(const ValueKey('story-caption')), findsNothing);
    await shot(tester, 'story-video');
    await tapStill(tester, find.byKey(const ValueKey('story-send')));
    await goesAway(tester, composer, timeout: const Duration(seconds: 60));
    await pumpUntil(tester, () => model.mine.any((s) => (storyFile(s)?['content_type'] as String? ?? '').startsWith('video/')), 'our video story');
    expect(model.mine.length, before + 2);
    await pumpFor(tester, const Duration(milliseconds: 600));
    await shot(tester, 'story-list-mine');

    // Ours, from the start: the photo first.
    await tapStill(tester, find.byKey(const ValueKey('my-story-0')));
    await showsUp(tester, find.byType(StoryViewer));
    await showsUp(tester, find.byKey(ValueKey('story-${storyKey(photo)}')));
    await pumpFor(tester, const Duration(milliseconds: 900));
    await shot(tester, 'story-photo-viewed');
    await tapStill(tester, find.byKey(const ValueKey('story-close')));
    await goesAway(tester, find.byType(StoryViewer));
  });

  testWidgets('a sticker pack from a picture: background removed, an emoji, published', (tester) async {
    final store = await openDemo(tester);
    await putMedia(tester);
    // The demo's packs installed, so the picker has its sticker tab.
    await store.guild.call('demo.sticker_chat', {'count': 1});
    await openChannel(tester, store, 'general');

    // The sticker picker's Manage, then Create sticker pack.
    await tapStill(tester, find.byKey(const ValueKey('expressions')));
    await showsUp(tester, find.byType(ExpressionPanel));
    await tapStill(tester, find.byKey(const ValueKey('expression-stickers')));
    await showsUp(tester, find.byTooltip('Manage sticker packs'));
    await pumpFor(tester, const Duration(milliseconds: 500));
    await tapStill(tester, find.byTooltip('Manage sticker packs'));
    await showsUp(tester, find.byKey(const ValueKey('create sticker pack')));
    await pumpFor(tester, const Duration(milliseconds: 600));
    await tapStill(tester, find.byKey(const ValueKey('create sticker pack')));
    await showsUp(tester, find.byKey(const ValueKey('maker new')));
    await pumpFor(tester, const Duration(milliseconds: 600));
    await tapStill(tester, find.byKey(const ValueKey('maker new')));
    await showsUp(tester, find.byKey(const ValueKey('maker title')));
    await pumpFor(tester, const Duration(milliseconds: 600));
    await tester.enterText(find.byKey(const ValueKey('maker title')), 'Night Owls');
    await pumpFor(tester, const Duration(milliseconds: 300));

    // A picture from the library becomes its first sticker.
    final tiles = find.byWidgetPredicate((w) => w.key is ValueKey<String> && (w.key as ValueKey<String>).value.startsWith('maker tile '));
    await tapStill(tester, find.byKey(const ValueKey('maker add')));
    askPick('photo');
    await showsUp(tester, tiles, timeout: pickWait);
    await pumpFor(tester, const Duration(seconds: 1));
    await shot(tester, 'maker-added');

    // Remove background (core's model, on the device), then an emoji.
    await tapStill(tester, tiles.first);
    final cutout = find.byKey(const ValueKey('maker cutout'));
    await showsUp(tester, cutout);
    await pumpFor(tester, const Duration(milliseconds: 600));
    final t0 = DateTime.now();
    await tapStill(tester, cutout);
    await pumpUntil(tester, () => find.descendant(of: cutout, matching: find.byIcon(Icons.undo_rounded)).evaluate().isNotEmpty, 'the background removed',
        timeout: const Duration(seconds: 90));
    // ignore: avoid_print (how long the model took here)
    print('SGMAKER cutout took ${DateTime.now().difference(t0).inMilliseconds} ms on ${platform()}');
    await pumpFor(tester, const Duration(seconds: 1));
    await shot(tester, 'maker-cutout');
    await tapStill(tester, find.byKey(const ValueKey('maker add emoji')));
    final sheet = find.byType(ExpressionPanel);
    await showsUp(tester, sheet);
    await tester.enterText(find.descendant(of: sheet, matching: find.byType(TextField)), 'owl');
    final owl = find.descendant(of: sheet, matching: find.byTooltip(':owl:'));
    await tapStill(tester, owl);
    await goesAway(tester, sheet);
    await showsUp(tester, find.byKey(const ValueKey('maker emoji 🦉')));
    await shot(tester, 'maker-sticker');
    await tester.pageBack();
    await goesAway(tester, cutout);

    // Publish: the pack opens as everyone will see it; then its link.
    final publish = find.byKey(const ValueKey('maker publish'));
    await tester.scrollUntilVisible(publish, 150, scrollable: find.byType(Scrollable).last);
    await pumpUntil(tester, () => tester.widget<FilledButton>(publish).onPressed != null, 'Publish ready');
    await tapStill(tester, publish);
    await showsUp(tester, find.byType(StickerPackSheet), timeout: const Duration(seconds: 60));
    await showsUp(tester, find.descendant(of: find.byType(StickerPackSheet), matching: find.text('Night Owls')));
    await pumpFor(tester, const Duration(seconds: 1));
    await shot(tester, 'maker-published-pack');
    Navigator.of(tester.element(find.byType(StickerPackSheet))).pop();
    await goesAway(tester, find.byType(StickerPackSheet));
    await showsUp(tester, find.byKey(const ValueKey('maker copy')));
    expect(find.textContaining('https://signal.art/addstickers/#pack_id='), findsOneWidget);
    await shot(tester, 'maker-published');
  });

  testWidgets('a plain group’s photo, from the photo library', (tester) async {
    final store = await openDemo(tester);
    await putMedia(tester);
    await store.selectServer('home');
    await pumpFor(tester, const Duration(milliseconds: 600));
    final family = store.allChannels.firstWhere((c) => c['name'] == 'Family');
    final g = family['group'] as String;
    Future<Map> view() async => await store.guild.call('plain_group', {'group': g}) as Map;
    // The demo makes us its admin a moment after it starts.
    final end = DateTime.now().add(const Duration(seconds: 30));
    while (((await view())['powers'] as Map)['edit_details'] != true) {
      if (DateTime.now().isAfter(end)) throw TestFailure('timed out waiting for us to be Family’s admin');
      await pumpFor(tester, const Duration(milliseconds: 300));
    }
    await store.selectChannel(family);
    await pumpFor(tester, const Duration(milliseconds: 500));
    showGroupSettings(tester.element(find.byType(HomeScreen)), store, g);
    await showsUp(tester, find.byKey(const ValueKey('group-photo')));
    await pumpFor(tester, const Duration(milliseconds: 800));
    await tapStill(tester, find.byKey(const ValueKey('group-photo')));
    askPick('photo');
    final settings = find.byType(GroupSettingsScreen);
    // The group's own, the big one: people have photos here too.
    final pictured = find.descendant(of: settings, matching: find.byWidgetPredicate((w) => w is CircleAvatar && w.radius == 44 && w.backgroundImage != null));
    await showsUp(tester, pictured, timeout: pickWait);
    expect(((await view())['photo'] as String?) ?? '', isNotEmpty);
    await showsUp(tester, find.byKey(const ValueKey('group-photo-remove')));
    await pumpFor(tester, const Duration(milliseconds: 600));
    await shot(tester, 'group-photo');
    await tapStill(tester, find.byKey(const ValueKey('group-photo-remove')));
    await goesAway(tester, pictured);
    expect(((await view())['photo'] as String?) ?? '', isEmpty);
  });
}
