// On the device, on the demo (./dev itest; see itest.dart): the image
// viewer (image_viewer.dart) from a chat picture, a profile photo, and a
// custom emoji's card (emoji_info.dart); then the sticker picker
// (sticker_panel.dart), sending one through the outbox, and a chat
// sticker's pack (sticker_pack.dart). Run with SG_OPEN set to a name the
// app doesn't know (./dev itest does), so nothing opens by itself and the
// notifications prompt stays away.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/expressions.dart' show ExpressionPanel, StickerChoice;
import 'package:signal_guilds/home.dart' show HomeScreen;
import 'package:signal_guilds/image_viewer.dart';
import 'package:signal_guilds/messages.dart' show MessageTile, PackImage;
import 'package:signal_guilds/profiles.dart' show showProfile;
import 'package:signal_guilds/sticker_pack.dart' show StickerPackSheet;
import 'package:signal_guilds/sticker_panel.dart';
import 'package:signal_guilds/store.dart';

import 'itest.dart';

Finder chatImage(String name) => find.byWidgetPredicate((w) => w is Semantics && w.properties.label == 'Image $name');

final viewer = find.byType(MediaViewer);
final gestures = find.byKey(const ValueKey('viewer-gestures'));

double zoomOf(WidgetTester tester) => tester.widget<Transform>(find.byKey(const ValueKey('viewer-zoom'))).transform.getMaxScaleOnAxis();

String details(WidgetTester tester) => tester.widget<Text>(find.byKey(const ValueKey('viewer-details'))).data ?? '';

Future<void> doubleTap(WidgetTester tester) async {
  final at = tester.getCenter(gestures);
  await tester.tapAt(at);
  await tester.pump(const Duration(milliseconds: 80));
  await tester.tapAt(at);
}

/// A sticker cell in the picker.
final stickerCells = find.byWidgetPredicate((w) => w.key is ValueKey<String> && (w.key as ValueKey<String>).value.startsWith('sticker '));

void main() {
  initBinding();

  testWidgets('viewer: a chat picture opens, zooms, pages, saves and closes', (tester) async {
    final store = await openDemo(tester);
    // The demo's bot posts owl-cam.png in #general; a picture of ours
    // after it, so there's a next one to swipe to.
    await openChannel(tester, store, 'general',
        ready: () => store.messages.any((m) => store.attachmentsOf(m).any((a) => a['file_name'] == 'owl-cam.png')), what: 'owl-cam.png');
    await store.sendAttachment(await testPicture('itest-dusk.png', '1f319'), 'dusk from the roof');
    await openChannel(tester, store, 'general',
        ready: () => store.messages.any((m) => store.attachmentsOf(m).any((a) => a['file_name'] == 'itest-dusk.png')), what: 'our picture');

    await reveal(tester, chatImage('owl-cam.png'));
    await tester.tap(chatImage('owl-cam.png').first);
    await showsUp(tester, viewer);
    await pumpFor(tester, const Duration(milliseconds: 600));
    final v = tester.state<MediaViewerState>(viewer);
    final n = v.widget.items.length;
    expect(v.item.name, 'owl-cam.png');
    expect(n, greaterThanOrEqualTo(2), reason: 'the chat has two pictures at least');
    expect(find.text('owl-cam.png'), findsOneWidget);
    expect(details(tester), contains('${v.index + 1} of $n'));
    expect(v.index, lessThan(n - 1), reason: 'ours came after it');
    await shot(tester, 'viewer-open');

    // Double-tap: 2×, and back.
    expect(zoomOf(tester), 1);
    await doubleTap(tester);
    await pumpUntil(tester, () => v.scale == 2, 'zoom 2× after a double-tap');
    expect(zoomOf(tester), closeTo(2, 0.001));
    await shot(tester, 'viewer-zoomed');
    await doubleTap(tester);
    await pumpUntil(tester, () => v.scale == 1, 'fitted again after a second double-tap');

    // Swipe to the next picture.
    final at = v.index;
    await tester.drag(gestures, const Offset(-300, 0));
    await pumpUntil(tester, () => v.index == at + 1, 'the next picture after a swipe');
    await pumpFor(tester, const Duration(milliseconds: 400));
    expect(details(tester), contains('${at + 2} of $n'));
    expect(find.text(v.item.name), findsOneWidget);
    await shot(tester, 'viewer-next');

    // Save: into Photos (iOS, add-only) or Pictures/sigcord (Android).
    final save = find.byKey(const ValueKey('viewer-save'));
    await pumpUntil(tester, () => tester.widget<TextButton>(save).onPressed != null, 'Save to be ready (the picture loaded)');
    await tester.tap(save);
    await pumpUntil(tester, () => v.note != null, 'a note after Save', timeout: const Duration(seconds: 30));
    expect(v.note, platform() == 'ios' ? 'Saved to Photos' : 'Saved to Pictures/sigcord');
    expect(find.byKey(const ValueKey('viewer-note')), findsOneWidget);
    await shot(tester, 'viewer-saved');

    // Swipe down: closed.
    await tester.drag(gestures, const Offset(0, 320));
    await goesAway(tester, viewer);
    expect(find.byType(HomeScreen), findsOneWidget);
  });

  testWidgets('viewer: a profile photo opens it, a custom emoji opens its card', (tester) async {
    final store = await openDemo(tester);
    await openChannel(tester, store, 'general');
    // Linus has a photo in the demo.
    final linus = store.memberList.firstWhere((m) => m['name'] == 'Linus');
    final home = tester.element(find.byType(HomeScreen));
    showProfile(home, store, linus['aci'] as String);
    final photo = find.byKey(const ValueKey('profile-photo'));
    await showsUp(tester, photo);
    await pumpFor(tester, const Duration(milliseconds: 500));
    await tester.tap(photo);
    await showsUp(tester, viewer);
    await pumpFor(tester, const Duration(milliseconds: 600));
    final v = tester.state<MediaViewerState>(viewer);
    expect(v.item.name, 'Linus');
    expect(v.widget.items, hasLength(1));
    await shot(tester, 'viewer-profile-photo');
    await tester.tap(find.byKey(const ValueKey('viewer-close')));
    await goesAway(tester, viewer);
    Navigator.of(tester.element(photo)).pop();
    await goesAway(tester, photo);

    // Ada's "evening owls :owl_eyes:": the emoji's card.
    final owl = store.emoji.firstWhere((e) => e['name'] == 'owl_eyes');
    final inChat = find.byWidgetPredicate((w) => w is PackImage && w.packId == owl['pack_id'] && w.stickerId == owl['sticker_id']);
    await reveal(tester, inChat);
    await showsUp(tester, pictureIn(inChat.first));
    await tester.tap(inChat.first);
    final card = find.byKey(const ValueKey('emoji-info'));
    await showsUp(tester, card);
    expect(find.descendant(of: card, matching: find.text(':owl_eyes:')), findsOneWidget);
    expect(find.descendant(of: card, matching: find.textContaining('A custom emoji from')), findsOneWidget);
    await shot(tester, 'emoji-card');
  });

  testWidgets('stickers: picker, tabs, preview, Manage, send, Recents, pack', (tester) async {
    final store = await openDemo(tester);
    // Two packs (Bouncy, animated; Doodles, still) installed, and Grace
    // sending a few into #memes.
    await store.guild.call('demo.sticker_chat', {'count': 4});
    await openChannel(tester, store, 'memes', ready: () => store.messages.where((m) => m['sticker'] != null).length >= 4, what: '4 stickers');
    // The chat opens at the first unread, above the stickers.
    await reveal(tester, find.byType(ChatSticker));
    await shot(tester, 'stickers-chat');

    Future<void> openPicker() async {
      await tester.tap(find.byKey(const ValueKey('expressions')));
      await showsUp(tester, find.byType(ExpressionPanel));
      await tester.tap(find.byKey(const ValueKey('expression-stickers')));
      await showsUp(tester, stickerCells);
      await pumpFor(tester, const Duration(milliseconds: 600));
    }

    await openPicker();
    // Under the box, with the chat still there.
    expect(find.byType(StickerChoice), findsOneWidget);
    expect(find.byType(MessageTile).hitTestable(), findsWidgets);
    await shot(tester, 'stickers-picker');

    // Another pack, by the strip.
    await tester.tap(find.byTooltip('Doodles'));
    await showsUp(tester, find.text('Doodles'));
    final doodle = ((await store.guild.call('sticker_shelf', {'server': store.serverId}) as List).cast<Json>().firstWhere((p) => p['title'] == 'Doodles')['pack'] as Json)['pack_id'];
    final cell = find.byWidgetPredicate((w) => w.key is ValueKey<String> && (w.key as ValueKey<String>).value.startsWith('sticker $doodle ')).hitTestable().first;
    await showsUp(tester, cell);
    final key = (tester.widget(cell).key! as ValueKey<String>).value; // "sticker <pack> <id>"
    final parts = key.split(' ');
    final packId = parts[1], stickerId = int.parse(parts[2]);
    await shot(tester, 'stickers-doodles');

    // Long-press: big until let go, and nothing sent.
    final big = find.descendant(of: find.byType(StickerChoice), matching: find.byKey(ValueKey('lightbox $packId $stickerId')));
    final hold = await tester.startGesture(tester.getCenter(cell));
    await pumpFor(tester, const Duration(milliseconds: 900));
    expect(big, findsOneWidget, reason: 'the long-pressed sticker, big');
    await shot(tester, 'stickers-preview');
    await hold.up();
    await pumpFor(tester, const Duration(milliseconds: 300));
    expect(big, findsNothing);

    // Manage: both packs, ours to reorder.
    await tester.tap(find.byTooltip('Manage sticker packs'));
    await showsUp(tester, find.byType(StickerManagePage));
    await showsUp(tester, find.text('YOURS, IN EVERY CHAT'));
    await showsUp(tester, find.byKey(ValueKey('manage $packId')));
    await shot(tester, 'stickers-manage');
    Navigator.of(tester.element(find.byType(StickerManagePage))).pop();
    await goesAway(tester, find.byType(StickerManagePage));

    // One tap sends it (through the outbox); the panel stays for the next.
    bool mine(Json m) => m['is_me'] == true && (m['sticker'] as Json?)?['sticker_id'] == stickerId && ((m['sticker'] as Json)['pack'] as Json)['pack_id'] == packId;
    final before = store.messages.where(mine).length;
    await tester.tap(cell);
    await pumpUntil(tester, () => store.messages.where(mine).length > before, 'our sticker in #memes');
    // In our message's tile (Grace may have sent the same sticker).
    final ours = find.descendant(of: find.byWidgetPredicate((w) => w is MessageTile && mine(w.msg)), matching: find.byType(ChatSticker));
    await showsUp(tester, ours);
    await pumpUntil(tester, () => store.messages.where(mine).every((m) => m['sending'] == null), 'our sticker to be sent');
    await shot(tester, 'stickers-sent');

    // Back closes the panel; the next open has it in Recents.
    expect(find.byType(ExpressionPanel), findsOneWidget);
    await tester.binding.handlePopRoute();
    await goesAway(tester, find.byType(ExpressionPanel));
    await openPicker();
    await tester.tap(find.byTooltip('Recent'));
    await showsUp(tester, find.text('Recent'));
    expect(find.byKey(ValueKey('sticker $packId $stickerId')), findsWidgets);
    await shot(tester, 'stickers-recents');
    await tester.binding.handlePopRoute();
    await goesAway(tester, find.byType(ExpressionPanel));

    // A sticker in the chat: a tap opens its pack, with its actions.
    await reveal(tester, ours);
    await showsUp(tester, pictureIn(ours.first));
    await tester.tap(ours.first);
    final pack = find.byType(StickerPackSheet);
    await showsUp(tester, pack);
    await showsUp(tester, find.text('Remove from my stickers'), timeout: const Duration(seconds: 10));
    await showsUp(tester, find.descendant(of: pack, matching: find.text('Doodles')));
    expect(find.descendant(of: pack, matching: find.byKey(ValueKey('pack sticker $stickerId'))), findsOneWidget);
    await shot(tester, 'stickers-pack');
  });
}
