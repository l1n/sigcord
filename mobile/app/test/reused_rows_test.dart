// A list reuses a row for another message or person. Its picture must be
// theirs, or nothing yet: never the last one's while the new one loads
// (switching channels showed one person's face beside another's name).
import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/attachments.dart' show AttachmentView;
import 'package:signal_guilds/dms.dart' show PersonAvatar;
import 'package:signal_guilds/forum.dart' show MediaCover;
import 'package:signal_guilds/messages.dart' show PackImage;
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/webhook_avatar.dart';

/// A 1×1 PNG.
final png = base64Decode('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==');

/// The first thing asked for is there; the others never come.
class _Store extends Fake implements GuildStore {
  Future<Uint8List?> _of(bool first) => first ? Future.value(png) : Completer<Uint8List?>().future;

  @override
  List<Json>? segmentsOf(String text) => [
        {'t': 'text', 'text': text}
      ];
  @override
  Future<Uint8List?> avatarOf(String aci) => _of(aci.startsWith('a'));
  @override
  Future<Uint8List?> attachmentBytes(Json a) => _of(a['id'] == 'a');
  @override
  Future<Uint8List?> image(String packId, String packKey, int stickerId) => _of(stickerId == 1);
}

void main() {
  final store = _Store();
  Json pic(String id) => {'id': id, 'content_type': 'image/png', 'kind': 'picture'};
  final rows = <String, Widget Function(bool first)>{
    'a person’s photo': (first) => PersonAvatar(store: store, name: first ? 'Linus' : 'Grace', seed: (first ? 'a' : 'b') * 36),
    'a webhook’s picture': (first) => WebhookAvatar(store: store, name: 'Dee', picture: pic(first ? 'a' : 'b')),
    'a media post’s cover': (first) => SizedBox(width: 100, height: 100, child: MediaCover(store: store, cover: pic(first ? 'a' : 'b'))),
    'a message’s picture': (first) =>
        AttachmentView(store: store, a: {...pic(first ? 'a' : 'b'), 'size': 70}, msg: {'author': 'ada', 'sent_at': first ? 1 : 2}),
    'an emoji': (first) => PackImage(store: store, packId: 'p', packKey: 'k', stickerId: first ? 1 : 2, size: 20),
  };
  bool shown(WidgetTester t) =>
      find.byType(Image).evaluate().isNotEmpty || t.widgetList<CircleAvatar>(find.byType(CircleAvatar)).any((c) => c.backgroundImage != null);

  for (final MapEntry(key: what, value: row) in rows.entries) {
    testWidgets('a reused row never shows the last one’s: $what', (tester) async {
      Widget page(bool first) => MaterialApp(home: Scaffold(body: Center(child: row(first))));
      await tester.pumpWidget(page(true));
      // Core's asked whether a file may come (downloads.dart), then it comes.
      await tester.pump();
      await tester.pump();
      expect(shown(tester), isTrue, reason: 'its own shows');
      await tester.pumpWidget(page(false));
      expect(shown(tester), isFalse, reason: 'the next one’s hasn’t loaded');
      await tester.pump();
      expect(shown(tester), isFalse);
    });
  }
}
