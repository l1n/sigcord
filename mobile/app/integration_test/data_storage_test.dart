// On the device, on the demo (./dev itest; see itest.dart): Data and
// storage (lib/data_storage.dart, docs/design/storage-and-downloads.md),
// with a file deleted there waiting in its chat for a tap; the size photos
// go at, above the composer; and a contact card typed in or of someone
// Signal knows (lib/share_contact.dart, docs/design/contact-cards.md).
// PhoneUITests (./dev itest ios phone testContact) picks one in iOS's own list.

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/attachments.dart' show PickedFile;
import 'package:signal_guilds/data_storage.dart';
import 'package:signal_guilds/downloads.dart' show DownloadPill;
import 'package:signal_guilds/home.dart' show HomeScreen;
import 'package:signal_guilds/share_contact.dart';
import 'package:signal_guilds/store.dart' show Json;

import 'itest.dart';

Finder _key(String k) => find.byKey(ValueKey(k));

/// The attach sheet, open; its Photo answers [files], if any.
Future<void> _attach(WidgetTester tester, [List<PickedFile> files = const []]) async {
  const channel = MethodChannel('signal_guilds/files');
  final messenger = TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
  if (files.isNotEmpty) {
    messenger.setMockMethodCallHandler(channel, (call) async => call.method != 'pick' ? null : {
          'files': [for (final f in files) {'path': f.path, 'name': f.name, 'size': f.size, 'mime': f.mime}],
          'failed': 0,
        });
    addTearDown(() => messenger.setMockMethodCallHandler(channel, null));
  }
  await tapStill(tester, find.byWidgetPredicate((w) => w is Tooltip && (w.message ?? '').startsWith('Upload a File')).last);
  await showsUp(tester, find.text('Photo'));
}

void main() {
  initBinding();

  testWidgets('what files take, one deleted, and it waits in its chat', (tester) async {
    final store = await openDemo(tester);
    await openChannel(tester, store, 'general', ready: () => store.messages.any((m) => pictured(m, owlCam)));
    // Drawn, so it's here.
    await reveal(tester, chatImage(owlCam));
    unawaited(showDataStorage(tester.element(find.byType(HomeScreen)), store));
    await showsUp(tester, _key('manage-storage'));
    await shot(tester, 'data-storage');
    await tapStill(tester, _key('manage-storage'));
    await showsUp(tester, _key('storage-total'));
    await showsUp(tester, _key('kind-photos'));
    await shot(tester, 'manage-storage');
    await tapStill(tester, _key('kind-photos'));
    final row = find.ancestor(of: find.text('photo.png'), matching: find.byType(ListTile));
    await showsUp(tester, row);
    expect(find.text('GIF'), findsWidgets);
    await shot(tester, 'storage-photos');
    await tapStill(tester, find.descendant(of: row, matching: find.byType(IconButton)));
    await showsUp(tester, find.text('Delete this file?'));
    await shot(tester, 'storage-delete');
    await tapStill(tester, find.widgetWithText(FilledButton, 'Delete'));
    await goesAway(tester, row);
    Navigator.of(tester.element(find.byType(HomeScreen, skipOffstage: false))).popUntil((r) => r.isFirst);
    await pumpFor(tester, const Duration(milliseconds: 800));

    // It waits, and comes when asked for.
    final waits = find.byType(DownloadPill);
    await showsUp(tester, waits);
    await reveal(tester, waits);
    await shot(tester, 'photo-waiting');
    await tapStill(tester, waits);
    await goesAway(tester, waits);
    await showsUp(tester, chatImage(owlCam));
  });

  testWidgets('photos go at Standard, or at High when that’s picked', (tester) async {
    final store = await openDemo(tester);
    await openChannel(tester, store, 'general');
    await _attach(tester, [await testPicture('itest-quality.png', '1f319')]);
    await tapStill(tester, find.text('Photo'));
    await showsUp(tester, _key('photo-quality'));
    bool on(String q) => tester.widget<ChoiceChip>(_key('quality-$q')).selected;
    expect((on('standard'), on('high')), (true, false));
    await shot(tester, 'photo-quality');
    await tapStill(tester, _key('quality-high'));
    await pumpUntil(tester, () => on('high') && !on('standard'), 'High');
    await tapStill(tester, find.byTooltip('Send').last);
    await goesAway(tester, _key('photo-quality'));
    await pumpUntil(tester, () => store.messages.any((m) => m['is_me'] == true && ((m['attachments'] as List?) ?? const []).isNotEmpty), 'the photo in the chat');
  });

  testWidgets('a contact: only what’s ticked goes', (tester) async {
    final store = await openDemo(tester);
    await openChannel(tester, store, 'general');
    await _attach(tester);
    await tapStill(tester, _key('attach-contact'));
    await showsUp(tester, find.byType(ShareContactScreen));
    await showsUp(tester, find.text('Ada'));
    await shot(tester, 'contact-people');
    await tapStill(tester, find.text('Ada'));
    await showsUp(tester, _key('share-contact-send'));
    final ticks = find.byType(CheckboxListTile);
    await showsUp(tester, ticks);
    expect(tester.widgetList<CheckboxListTile>(ticks).every((t) => t.value == false), isTrue, reason: 'nothing ticked for them');
    await shot(tester, 'contact-form');
    await tapStill(tester, find.widgetWithText(CheckboxListTile, 'Phone number'));
    await pumpUntil(tester, () => _key('share-contact-why').evaluate().isEmpty, 'nothing missing');
    await shot(tester, 'contact-ticked');
    await tapStill(tester, _key('share-contact-send'));
    await goesAway(tester, find.byType(ShareContactScreen));
    Iterable<Json> cards() => store.messages.where((m) => m['is_me'] == true && '${m['special']}'.contains('contact'));
    await pumpUntil(tester, () => cards().isNotEmpty, 'the card in the chat');
    await pumpFor(tester, const Duration(milliseconds: 800));
    await shot(tester, 'contact-sent');
  });
}
