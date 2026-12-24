// Mark Unread on the phone (DESIGN.md, Navigation: Mark Unread): a
// message's sheet and a chat's or channel's menu offer it where core's
// `can_mark_unread` says, and the store asks core: opening a chat starts a
// visit (`open_chat`), the open chat reads through `read_open` (which
// leaves a chat marked unread during the visit), and Mark unread on a
// message takes the open chat's NEW line again. The native library isn't
// loaded under `flutter test`, so core is a fake.

import 'dart:async';
import 'dart:typed_data';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/admin.dart' show showChannelSheet;
import 'package:signal_guilds/dms.dart' show showChatMenu;
import 'package:signal_guilds/messages.dart' show MessageTile;
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/store.dart';
import 'package:signal_guilds/theme.dart';

const _at = 1765800000000;

class _Guild extends Fake implements Guild {
  final calls = <(String, Map<String, dynamic>)>[];
  final _changes = StreamController<Map<String, dynamic>>.broadcast();

  /// What `open_chat` answers next.
  Json? opened;
  Json? marker;

  @override
  Stream<Map<String, dynamic>> get changes => _changes.stream;

  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    calls.add((method, params));
    switch (method) {
      case 'messages':
        return <dynamic>[];
      case 'open_chat':
        return opened;
      case 'unread_marker':
        return marker;
      case 'groups_in_common':
        return {'servers': [], 'groups': [], 'summary': 'No servers or groups in common'};
      case 'blocked':
        return <dynamic>[];
    }
    return null;
  }

  @override
  Future<dynamic> callApart(String method, [Map<String, dynamic> params = const {}]) => call(method, params);

  List<String> get methods => [for (final c in calls) c.$1];
}

/// The real store on the fake core, for the menus and the store's calls.
class _RealStore extends GuildStore {
  _RealStore(_Guild super.g) {
    me = 'me';
    serverId = 'home';
    tree = {'name': 'Signal', 'permissions': <dynamic>[], 'can': <String, dynamic>{}, 'caps': <String, dynamic>{}};
  }
}

/// Only what a message's row and sheet use.
class _TileStore extends Fake implements GuildStore {
  @override
  final _Guild guild = _Guild();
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
  @override
  Future<void> run(Future<dynamic> Function() f) async {
    await f();
  }

  final marked = <int>[];
  @override
  Future<void> markUnread(Json msg) async => marked.add(msg['sent_at'] as int);
}

Json _msg(String text, {String author = 'ada', Map<String, bool> actions = const {}}) => {
      'group': 'g',
      'author': author,
      'author_name': author == 'me' ? 'You' : 'Ada',
      'author_color': null,
      'is_me': author == 'me',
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
      'actions': actions,
      'grouped': false,
    };

Widget host(void Function(BuildContext) open) => MaterialApp(
      home: Scaffold(body: Builder(builder: (ctx) => Center(child: TextButton(onPressed: () => open(ctx), child: const Text('open'))))),
    );

void tall(WidgetTester tester) {
  tester.view.physicalSize = const Size(1080, 3200);
  tester.view.devicePixelRatio = 2;
  addTearDown(tester.view.reset);
}

void main() {
  final binding = TestWidgetsFlutterBinding.ensureInitialized();

  testWidgets('a message’s sheet has Mark unread where core says, and it asks the store', (tester) async {
    tall(tester);
    final store = _TileStore();
    Future<void> sheet(Json msg) async {
      await tester.pumpWidget(const SizedBox());
      await tester.pumpWidget(MaterialApp(
        theme: buildTheme(),
        home: Scaffold(body: ListView(children: [MessageTile(store: store, msg: msg, grouped: false, onEdit: (_) {})])),
      ));
      await tester.pump();
      await tester.longPress(find.textContaining(msg['body'] as String, findRichText: true));
      await tester.pumpAndSettle();
    }

    await sheet(_msg('ours', author: 'me'));
    expect(find.text('Mark Unread'), findsNothing, reason: 'ours never count as unread');
    await sheet(_msg('theirs', actions: {'can_mark_unread': true}));
    expect(find.byKey(const ValueKey('message-mark-unread')), findsOneWidget);
    await tester.tap(find.text('Mark Unread'));
    await tester.pumpAndSettle();
    expect(store.marked, [_at]);
    expect(find.text('Mark Unread'), findsNothing, reason: 'the sheet closed');
  });

  testWidgets('a chat’s menu and a channel’s sheet: Mark unread where Mark as read isn’t', (tester) async {
    tall(tester);
    final g = _Guild();
    final store = _RealStore(g);
    Future<void> open(void Function(BuildContext) show) async {
      await tester.pumpWidget(const SizedBox());
      await tester.pumpWidget(host(show));
      await tester.tap(find.text('open'));
      await tester.pumpAndSettle();
    }

    // Something to read: Mark as read, not Mark unread.
    await open((ctx) => showChatMenu(ctx, store, {'kind': 'dm', 'peer': 'ada', 'name': 'Ada', 'group': 'g-ada', 'unread': 2, 'can_mark_read': true}));
    expect(find.text('Mark As Read'), findsOneWidget);
    expect(find.text('Mark Unread'), findsNothing);
    // Nothing to read: Mark unread, and it marks that chat.
    await open((ctx) => showChatMenu(ctx, store, {'kind': 'dm', 'peer': 'ada', 'name': 'Ada', 'group': 'g-ada', 'can_mark_unread': true}));
    expect(find.byKey(const ValueKey('chat-mark-unread')), findsOneWidget);
    await tester.tap(find.text('Mark Unread'));
    await tester.pumpAndSettle();
    expect(g.calls.where((c) => c.$1 == 'mark_chat_unread').map((c) => c.$2), [
      {'group': 'g-ada'}
    ]);

    store.serverId = 'srv';
    await open((ctx) => showChannelSheet(ctx, store, {'id': 'c1', 'kind': 'text', 'name': 'general', 'group': 'g-general', 'joined': true, 'can_mark_unread': true}));
    await tester.tap(find.text('Mark Unread'));
    await tester.pumpAndSettle();
    expect(g.calls.where((c) => c.$1 == 'mark_chat_unread').map((c) => c.$2['group']), ['g-ada', 'g-general']);
  });

  test('opening starts a visit before reading; the open chat reads through read_open', () async {
    binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    final g = _Guild();
    final store = _RealStore(g)..serverId = 'srv';
    const general = {'group': 'g1', 'name': 'general', 'kind': 'text'};
    await store.selectChannel(general);
    final m = g.methods;
    expect(m.indexOf('open_chat'), lessThan(m.indexOf('read_open')), reason: 'the NEW line is taken before the read');
    expect(m, isNot(contains('mark_read')), reason: 'mark_read reads whatever the mark: the open chat doesn’t use it');
    expect(m, isNot(contains('unread_marker')));

    // Mark unread on someone else's message: the NEW line moves there.
    g.marker = {'author': 'ada', 'sent_at': _at, 'count': 3, 'more': false, 'depth': 5, 'acted': 0};
    // (run: the fake has no channel list to reload.)
    await store.run(() => store.markUnread({'group': 'g1', 'author': 'ada', 'sent_at': _at}));
    expect(g.calls.where((c) => c.$1 == 'mark_unread').map((c) => c.$2), [
      {'group': 'g1', 'author': 'ada', 'sent_at': _at}
    ]);
    expect(store.unreadMarker?['sent_at'], _at);
    expect(store.unreadDismissed, isFalse);

    // Tapping the open chat again is coming back to it: a new visit, whose
    // line is core's (open_chat), as on the computer: a new one opens the
    // list there, and with none, the old line goes and the list stays put.
    g.calls.clear();
    g.opened = {'author': 'bo', 'sent_at': _at + 5, 'count': 1, 'more': false, 'depth': 2, 'acted': 0};
    store.jumpTarget = 'ada:$_at';
    var visit = store.visit;
    await store.selectChannel(general);
    expect(g.methods, containsAllInOrder(['open_chat', 'read_open']));
    expect(store.unreadMarker?['sent_at'], _at + 5);
    expect(store.visit, visit + 1, reason: 'the list opens at the new line');
    expect(store.jumpTarget, isNull, reason: 'not at the last visit’s jump');
    g.opened = null;
    visit = store.visit;
    await store.selectChannel(general);
    expect(store.unreadMarker, isNull, reason: 'read: no line, as core says (it was kept)');
    expect(store.visit, visit, reason: 'nothing to open at: the list stays where it is');
  });

  test('Mark unread in a chat’s menu asks core, and reloads the list', () async {
    final g = _Guild();
    final store = _RealStore(g);
    g.calls.clear();
    await store.run(() => store.markChatUnread('g-ada'));
    expect(g.methods, containsAllInOrder(['mark_chat_unread', 'channels']));
  });
}
