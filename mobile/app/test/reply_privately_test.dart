// Replying privately on the phone (docs/design/private-replies.md): a
// message's sheet has it where core says, it opens the chat with the author
// and answers there, the message goes to core with its own chat; and a
// quote of another chat's message says which and opens it.

import 'dart:async';
import 'dart:typed_data';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/messages.dart' show MessageTile;
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/store.dart';
import 'package:signal_guilds/theme.dart';

const _at = 1765800000000;

class _Store extends Fake implements GuildStore {
  /// The chat opening comes to: null if it can't.
  String? opens = 'dm-ada';
  final went = <String>[];
  Json? answering;
  @override
  String? group = 'g';
  @override
  Future<void> openDm(String aci, {bool jump = false}) async {
    went.add('$aci, back: $jump');
    group = opens ?? group;
  }

  @override
  void setReply(Json? msg) => answering = msg;
  @override
  Future<void> jumpToMessage(String group, String author, int sentAt, {String? server}) async => went.add('$server $group $author $sentAt');
  @override
  Json? channel = {'group': 'g', 'kind': 'text', 'name': 'general', 'can_send': true, 'can_react': true};
  @override
  String? serverId = 's';
  @override
  int? actionsFor;
  @override
  List<Json> emoji = [];
  @override
  bool get isHome => false;
  @override
  List<Json> get allChannels => [channel!];
  @override
  DateTime? get timedOutUntil => null;
  @override
  List<Json> get memberList => const [];
  @override
  List<Json> attachmentsOf(Json msg) => const [];
  @override
  List<Json>? segmentsOf(String text) => null;
  @override
  Future<Uint8List?> avatarOf(String aci) async => null;
  @override
  Future<Uint8List?> attachmentBytes(Json a) async => null;
  @override
  bool can(String p) => false;
  @override
  Future<List<Json>> threads({String? group}) async => const [];
  @override
  Future<List<Json>> menuCommands(String kind) async => const [];
  @override
  void addListener(VoidCallback listener) {}
  @override
  void removeListener(VoidCallback listener) {}
}

class _Guild extends Fake implements Guild {
  final calls = <(String, Map<String, dynamic>)>[];
  final _changes = StreamController<Map<String, dynamic>>.broadcast();
  @override
  Stream<Map<String, dynamic>> get changes => _changes.stream;
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    calls.add((method, params));
    return method == 'messages' ? <dynamic>[] : null;
  }
}

Json _msg({bool may = true, Json? quote}) => {
      'group': 'g',
      'author': 'ada',
      'author_name': 'Ada',
      'author_color': null,
      'is_me': false,
      'sent_at': _at,
      'body': 'hello',
      'source': 'hello',
      'spans': [
        {
          'segment': {'t': 'text', 'text': 'hello'}
        }
      ],
      'reactions': const <Json>[],
      'attachments': const <Json>[],
      'actions': {'can_reply_privately': may},
      'quote': quote,
      'grouped': false,
    };

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  Future<(_Store, List<Json>)> tile(WidgetTester tester, Json msg) async {
    tester.view.physicalSize = const Size(1080, 3200);
    tester.view.devicePixelRatio = 2;
    addTearDown(tester.view.reset);
    final store = _Store(), here = <Json>[];
    await tester.pumpWidget(MaterialApp(
      theme: buildTheme(),
      home: Scaffold(body: ListView(children: [MessageTile(store: store, msg: msg, grouped: false, onEdit: (_) {}, onQuote: here.add)])),
    ));
    await tester.pump();
    return (store, here);
  }

  final row = find.byKey(const ValueKey('reply-privately'));
  Future<void> sheet(WidgetTester tester) async {
    await tester.longPress(find.textContaining('hello', findRichText: true));
    await tester.pumpAndSettle();
  }

  testWidgets('the sheet has it only where core says', (tester) async {
    await tile(tester, _msg(may: false));
    await sheet(tester);
    expect(row, findsNothing);
  });

  testWidgets('it opens the chat with the author, answering there', (tester) async {
    final msg = _msg();
    final (store, _) = await tile(tester, msg);
    await sheet(tester);
    expect(find.descendant(of: row, matching: find.text('Reply Privately')), findsOneWidget);
    await tester.tap(row);
    await tester.pumpAndSettle();
    expect(store.went, ['ada, back: true']);
    expect(store.answering, same(msg));
  });

  testWidgets('a chat that doesn’t open leaves no reply in this one', (tester) async {
    final (store, _) = await tile(tester, _msg());
    store.opens = null;
    await sheet(tester);
    await tester.tap(row);
    await tester.pumpAndSettle();
    expect(store.answering, isNull);
  });

  Json quote(Json? from) => {'author': 'me', 'author_name': 'Mo', 'author_color': null, 'sent_at': 42, 'text': 'the last ticket?', 'from': from};

  testWidgets('a quote from another chat names it, and a tap goes there', (tester) async {
    final (store, here) = await tile(tester, _msg(quote: quote({'group': 'club', 'server': null, 'thread': null, 'name': 'Book club'})));
    expect(find.text('Book club'), findsOneWidget);
    await tester.tap(find.text('Book club'));
    await tester.pumpAndSettle();
    expect(store.went, ['null club me 42']);
    expect(here, isEmpty);
  });

  testWidgets('one of this chat is found here', (tester) async {
    final (store, here) = await tile(tester, _msg(quote: quote(null)));
    expect(find.byKey(const ValueKey('quote-from')), findsNothing);
    await tester.tap(find.textContaining('the last ticket?', findRichText: true));
    await tester.pumpAndSettle();
    expect(store.went, isEmpty);
    expect(here.single['sent_at'], 42);
  });

  test('the message goes to core with its own chat', () async {
    final g = _Guild();
    final store = GuildStore(g);
    await store.selectChannel(const {'group': 'dm-ada', 'name': 'Ada', 'kind': 'dm'});
    store.replyTo = _msg();
    await store.send('me');
    expect(g.calls.lastWhere((c) => c.$2['reply_to'] != null).$2, containsPair('reply_to', {'group': 'g', 'author': 'ada', 'sent_at': _at}));
  });
}
