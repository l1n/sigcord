// A webhook's or bridged author's avatar (webhook_avatar.dart): the picture
// its host sent, fetched like an attachment, else the initial; their card;
// and their name, picture and APP tag in the message row, search, the
// inbox and the reply bar, not their host's. The native library isn't
// loaded under `flutter test`: the store is a fake with what these read
// (guild-core tests the data path, the quote's name and the demo's
// picture).
import 'dart:convert';
import 'dart:typed_data';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/inbox.dart' show InboxRow;
import 'package:signal_guilds/messages.dart' show MessageTile;
import 'package:signal_guilds/search.dart' show SearchHitRow;
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/theme.dart';
import 'package:signal_guilds/webhook_avatar.dart';

import 'pump_until.dart';

/// A 1×1 PNG.
final png = base64Decode('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==');

/// Just what the avatar needs: names' text, and attachment bytes by id.
class _Store extends Fake implements GuildStore {
  _Store(this.files);
  final Map<String, Uint8List?> files;
  final asked = <String>[];

  @override
  List<Json>? segmentsOf(String text) => [
        {'t': 'text', 'text': text}
      ];

  @override
  Future<Uint8List?> attachmentBytes(Json a) async {
    asked.add(a['id'] as String);
    return files[a['id']];
  }

  // And what a message tile reads.
  @override
  Json? channel = {'group': 'g1', 'kind': 'text', 'can_react': true, 'can_send': false};
  @override
  int? actionsFor;
  @override
  List<Json> emoji = [];
  @override
  bool get isHome => true;
  @override
  DateTime? get timedOutUntil => null;
  @override
  List<Json> get memberList => const [];
  @override
  List<Json> attachmentsOf(Json msg) => const [];
  @override
  Future<Uint8List?> avatarOf(String aci) async => null;
  @override
  bool can(String p) => false;
}

Widget app(Widget child) => MaterialApp(debugShowCheckedModeBanner: false, theme: buildTheme(), home: Scaffold(body: Center(child: child)));

Json pic(String id) => {'id': id, 'content_type': 'image/png', 'size': 70, 'kind': 'picture'};

/// Dee's post, from Discord through the bridge on Ada's account (or, with
/// no [from], through a webhook Ada's app hosts).
Json dee({String? from = 'Discord'}) => {
      'group': 'g1',
      'author': 'ada-aci',
      'author_name': 'Ada',
      'author_color': null,
      'sent_at': DateTime(2026, 12, 15, 10).millisecondsSinceEpoch,
      'body': 'hello from Discord',
      'spans': const [],
      'reactions': const [],
      'webhook': 'Dee',
      'webhook_avatar': pic('dee'),
      if (from != null) 'bridged_from': from,
      // Core's (guild_core::name_tag).
      'tag': from == null ? {'mark': 'app', 'said': 'app'} : {'mark': 'discord', 'said': 'from $from', 'tip': 'From $from', 'ink': 0x5865F2},
    };

void main() {
  testWidgets('shows the picture its host sent', (tester) async {
    final store = _Store({'dee': png});
    await tester.pumpWidget(app(WebhookAvatar(store: store, name: 'Dee', picture: pic('dee'))));
    await tester.pump();
    expect(store.asked, ['dee'], reason: 'fetched like an attachment');
    expect(find.byKey(const ValueKey('webhook-picture')), findsOneWidget);
    expect(find.byType(Image), findsOneWidget);
    expect(find.text('D'), findsNothing);
    // Round, in the message row's 44-wide slot too.
    await tester.pumpWidget(app(SizedBox(width: 44, child: WebhookAvatar(store: store, name: 'Dee', picture: pic('dee')))));
    await tester.pump();
    expect(tester.getSize(find.byKey(const ValueKey('webhook-picture'))), const Size(40, 40));
  });

  testWidgets('falls back to the initial: no picture, none to be had, or one that is not an image', (tester) async {
    final store = _Store({'gone': null, 'junk': Uint8List.fromList(utf8.encode('not a picture'))});
    await tester.pumpWidget(app(WebhookAvatar(store: store, name: 'Eve')));
    await tester.pump();
    expect(find.text('E'), findsOneWidget);
    expect(find.byType(Image), findsNothing);
    expect(store.asked, isEmpty, reason: 'nothing to fetch');

    await tester.pumpWidget(app(WebhookAvatar(store: store, name: 'Gus', picture: pic('gone'))));
    await tester.pump();
    expect(find.text('G'), findsOneWidget);
    expect(find.byKey(const ValueKey('webhook-picture')), findsNothing);

    await tester.pumpWidget(app(WebhookAvatar(store: store, name: 'Jo', picture: pic('junk'))));
    await tester.pump();
    // Decoding runs outside the test's fake clock: wait for it, not for a
    // fixed time a busy machine can outlast (pump_until.dart).
    await pumpUntil(tester, () => find.text('J').evaluate().isNotEmpty, "the initial for bytes that won't decode");
    expect(find.text('J'), findsOneWidget, reason: "bytes that won't decode show the initial");
  });

  testWidgets('the initial while the picture loads', (tester) async {
    final store = _Store({'dee': png});
    await tester.pumpWidget(app(WebhookAvatar(store: store, name: 'Dee', picture: pic('dee'))));
    expect(find.text('D'), findsOneWidget);
    await tester.pump();
    expect(find.text('D'), findsNothing);
  });

  test('who a message shows as, and where a webhook post came from', () {
    expect(replyName(dee()), 'Dee', reason: '"Replying to Dee", not her host');
    expect(replyName({'author_name': 'Ada'}), 'Ada');
    expect(webhookOrigin(dee()), "From Discord, bridged by Ada's account.");
    expect(webhookOrigin(dee(from: null)), "Posted through a webhook that Ada's app hosts.");
  });

  testWidgets("a webhook author's card: picture, name, mark, where it came from, and the host a tap away", (tester) async {
    final store = _Store({'dee': png});
    final viewed = <String>[];
    await tester.pumpWidget(app(Builder(
        builder: (context) =>
            TextButton(onPressed: () => showWebhookCard(context, store, dee(), onViewHost: viewed.add), child: const Text('open')))));
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('webhook-card')), findsOneWidget);
    expect(find.byKey(const ValueKey('webhook-picture')), findsOneWidget);
    expect(find.text('Dee'), findsOneWidget);
    expect(find.byKey(const ValueKey('mark-discord')), findsOneWidget);
    expect(find.text("From Discord, bridged by Ada's account."), findsOneWidget);
    expect(find.text('View Ada'), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('webhook-card-host')));
    await tester.pumpAndSettle();
    expect(viewed, ['ada-aci'], reason: "the host's own profile");
    expect(find.byKey(const ValueKey('webhook-card')), findsNothing, reason: 'the card closes first');
  });

  testWidgets("tapping a webhook post's picture or name opens its card, not the host's profile", (tester) async {
    final store = _Store({'dee': png});
    Future<void> show(Json msg) => tester.pumpWidget(MaterialApp(
        theme: buildTheme(), home: Scaffold(body: ListView(children: [MessageTile(store: store, msg: msg, grouped: false)]))));
    await show(dee(from: null));
    await tester.pump();
    expect(find.text('APP'), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('webhook-avatar')));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('webhook-card')), findsOneWidget);
    expect(find.text("Posted through a webhook that Ada's app hosts."), findsOneWidget);
    Navigator.of(tester.element(find.byKey(const ValueKey('webhook-card')))).pop();
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('webhook-card')), findsNothing);
    await tester.tap(find.text('Dee'));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('webhook-card')), findsOneWidget, reason: 'the name opens it too');
  });

  testWidgets('search and the inbox show a webhook author as the chat does', (tester) async {
    final store = _Store({'dee': png});
    await tester.pumpWidget(app(SearchHitRow(store: store, hit: {'message': dee(), 'title': '#general · Night Owls', 'server': 's1'})));
    await tester.pump();
    expect(find.text('Dee'), findsOneWidget);
    expect(find.byKey(const ValueKey('mark-discord')), findsOneWidget);
    expect(find.text('Ada'), findsNothing, reason: 'not the host');
    expect(find.byKey(const ValueKey('webhook-picture')), findsOneWidget);

    final item = <String, dynamic>{
      'message': dee(),
      'kind': 'reply',
      'server': 's1',
      'server_name': 'Night Owls',
      'chat': 'general',
      'chat_kind': 'text',
      'thread': null,
      'thread_name': null,
      'unread': false,
    };
    await tester.pumpWidget(app(InboxRow(item: item, onJump: () {}, store: store)));
    await tester.pump();
    expect(find.text('Dee'), findsOneWidget);
    expect(find.byKey(const ValueKey('mark-discord')), findsOneWidget);
    expect(find.text('Ada'), findsNothing);
    expect(find.byKey(const ValueKey('webhook-picture')), findsOneWidget);
    // Without a store (as the inbox's own tests run): the initial.
    await tester.pumpWidget(app(InboxRow(item: item, onJump: () {})));
    await tester.pump();
    expect(find.text('Dee'), findsOneWidget);
    expect(find.text('D'), findsOneWidget);
    expect(find.byKey(const ValueKey('mark-discord')), findsOneWidget);
  });
}
