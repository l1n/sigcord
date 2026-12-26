// Forward on the phone (docs/design/forwarding.md): a message's sheet has
// it where core's `can_forward` says; the picker lists core's
// share_targets, picks up to core's most, sends what's typed with it, and
// says what core says, of a refusal too. Closed while its files are being
// fetched, it stops them. The words and the search are core's, through the
// host library; the chats and the sending are a fake.

import 'dart:async';
import 'dart:typed_data';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/forward.dart';
import 'package:signal_guilds/messages.dart' show MessageTile;
import 'package:signal_guilds/native.dart' show Guild, NativeError;
import 'package:signal_guilds/store.dart';
import 'package:signal_guilds/theme.dart';

const _at = 1765800000000;

class _Guild extends Fake implements Guild {
  final asked = <(String, Map<String, dynamic>)>[];
  Future<dynamic> Function() answer = () async => 'Forwarded to Ada';

  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    if (method == 'share_targets') {
      return [
        {'group': 'g-Ada', 'name': 'Ada', 'kind': 'dm', 'peer': 'ada', 'server': null, 'server_name': 'Signal'},
        for (final n in ['Grace', 'Linus', 'Dee', 'Mo']) {'group': 'g-$n', 'name': n, 'kind': 'group', 'server': null, 'server_name': 'Signal'},
        {'group': 'g-general', 'name': 'general', 'kind': 'text', 'server': 's1', 'server_name': 'Book club'},
      ];
    }
    asked.add((method, params));
    return method == 'forward_message' ? answer() : null;
  }

  Map<String, dynamic> last(String method) => asked.lastWhere((a) => a.$1 == method).$2;
}

class _Store extends Fake implements GuildStore {
  @override
  final _Guild guild = _Guild();
  final notices = <String>[];
  @override
  void showNotice(String text) => notices.add(text);
  @override
  Json? channel = {'group': 'g', 'kind': 'text', 'name': 'general', 'can_send': true, 'can_react': true};
  @override
  String? get group => 'g';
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

Json _msg(String text, {bool forward = true}) => {
      'group': 'g',
      'author': 'ada',
      'author_name': 'Ada',
      'author_color': null,
      'is_me': false,
      'sent_at': _at,
      'body': text,
      'source': text,
      'spans': [
        {
          'segment': {'t': 'text', 'text': text}
        }
      ],
      'reactions': const <Json>[],
      'attachments': const <Json>[],
      'actions': {'can_forward': forward},
      'grouped': false,
    };

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  Future<_Store> open(WidgetTester tester, {bool forward = true}) async {
    tester.view.physicalSize = const Size(1080, 3200);
    tester.view.devicePixelRatio = 2;
    addTearDown(tester.view.reset);
    final store = _Store();
    await tester.pumpWidget(MaterialApp(
      theme: buildTheme(),
      home: Scaffold(body: ListView(children: [MessageTile(store: store, msg: _msg('hello', forward: forward), grouped: false, onEdit: (_) {})])),
    ));
    await tester.pump();
    await tester.longPress(find.textContaining('hello', findRichText: true));
    await tester.pumpAndSettle();
    return store;
  }

  Future<_Store> picker(WidgetTester tester) async {
    final store = await open(tester);
    await tester.tap(find.text('Forward'));
    await tester.pumpAndSettle();
    expect(find.text('Forward to'), findsOneWidget);
    return store;
  }

  final send = find.byKey(const ValueKey('forward-send'));

  testWidgets('the sheet has it only where core says', (tester) async {
    await open(tester, forward: false);
    expect(find.byKey(const ValueKey('message-forward')), findsNothing);
  });

  testWidgets('taller than the screen, the sheet ends under the status bar', (tester) async {
    await open(tester);
    tester.view.physicalSize = const Size(1080, 240);
    tester.view.padding = tester.view.viewPadding = const FakeViewPadding(top: 100);
    await tester.pumpAndSettle();
    expect(tester.getRect(find.byType(BottomSheet)), const Rect.fromLTRB(0, 50, 540, 120));
  });

  testWidgets('a person’s name and a group’s line up', (tester) async {
    await picker(tester);
    expect(tester.getTopLeft(find.text('Ada').last).dx, tester.getTopLeft(find.text('Grace')).dx);
  });

  testWidgets('chats are found and picked, up to five, and it goes with what’s typed', (tester) async {
    final store = await picker(tester);
    expect(find.text('Pick up to 5 chats'), findsOneWidget);
    expect(tester.widget<FilledButton>(send).onPressed, isNull, reason: 'nothing picked');

    await tester.enterText(find.byType(TextField).first, 'book');
    await tester.pumpAndSettle();
    expect((find.text('general').evaluate().length, find.text('Ada').evaluate().length), (1, 0), reason: 'core’s search');
    await tester.enterText(find.byType(TextField).first, 'zz');
    await tester.pumpAndSettle();
    expect(find.text('No chats by that name. Only ones you can post in are listed.'), findsOneWidget);
    await tester.enterText(find.byType(TextField).first, '');
    await tester.pumpAndSettle();

    for (final n in ['Mo', 'Ada', 'Grace', 'Linus', 'Dee', 'general']) {
      await tester.tap(find.byKey(ValueKey('forward-g-$n')));
      await tester.pump();
    }
    expect(find.text('5 chats, the most at once'), findsOneWidget, reason: 'the sixth isn’t taken');
    for (final n in ['Grace', 'Linus', 'Dee']) {
      await tester.tap(find.byKey(ValueKey('forward-g-$n')));
      await tester.pump();
    }
    expect(find.text('2 chats'), findsOneWidget);
    await tester.enterText(find.byKey(const ValueKey('forward-note')), 'look');
    await tester.tap(send);
    await tester.pumpAndSettle();
    final asked = {...store.guild.last('forward_message')}..remove('key');
    expect(asked, {
      'group': 'g',
      'author': 'ada',
      'sent_at': _at,
      'to': ['g-Mo', 'g-Ada'],
      'note': 'look'
    });
    expect(store.notices, ['Forwarded to Ada'], reason: 'core’s words');
    expect(find.text('Forward to'), findsNothing, reason: 'closed');
    expect(store.guild.asked.where((a) => a.$1 == 'cancel_forward'), isEmpty);
  });

  testWidgets('a refusal is said in the picker, which stays', (tester) async {
    final store = await picker(tester);
    store.guild.answer = () async => throw NativeError('slowmode: wait 5 s', code: 'slowmode', wait: 5, text: 'Slowmode is on.');
    await tester.tap(find.byKey(const ValueKey('forward-g-Ada')));
    await tester.pump();
    await tester.tap(send);
    await tester.pumpAndSettle();
    expect(find.text('Slowmode is on.'), findsOneWidget);
    expect(store.notices, isEmpty);
    expect(tester.widget<FilledButton>(send).onPressed, isNotNull, reason: 'to try again');
  });

  testWidgets('its files’ progress shows, and closing it stops them', (tester) async {
    final store = await picker(tester);
    final done = Completer<dynamic>();
    store.guild.answer = () => done.future;
    await tester.tap(find.byKey(const ValueKey('forward-g-Ada')));
    await tester.pump();
    await tester.tap(send);
    await tester.pump();
    Forwarding.apply({'type': 'forwarding', 'done': 0, 'total': 1, 'text': 'Getting the photo…'});
    await tester.pump();
    expect(find.text('Getting the photo…'), findsOneWidget);
    final key = store.guild.last('forward_message')['key'];
    tester.state<NavigatorState>(find.byType(Navigator)).pop();
    // Not pumpAndSettle before it's closed: its spinner turns.
    await tester.pump();
    await tester.pump(const Duration(seconds: 1));
    expect(store.guild.last('cancel_forward'), {'key': key});
    done.completeError(NativeError('cancelled'));
    await tester.pumpAndSettle();
    expect(store.notices, isEmpty);
  });
}
