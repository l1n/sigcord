// Groups in common (in_common.dart; DESIGN.md, Groups in common): the
// friend map's card, the profile and member sheets, and a 1:1 chat's
// start and details, against fakes of the core's groups_in_common.
import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/admin.dart' show showMemberSheet;
import 'package:signal_guilds/dms.dart' show showChatMenu;
import 'package:signal_guilds/friend_map.dart';
import 'package:signal_guilds/in_common.dart';
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/profiles.dart' show showProfile;
import 'package:signal_guilds/store.dart';

import 'friend_map_test.dart' show FakeSource, enabledView;

/// What the core answers for the demo's Ada: Night Owls (two channels
/// we share, her nickname there) and Book Club.
Json adaInCommon() => {
      'servers': [
        {
          'id': 'srv-owls',
          'name': 'Night Owls',
          'icon_emoji': '🦉',
          'nickname': 'Countess',
          'channels': [
            {'id': 'c1', 'group': 'g-general', 'name': 'general', 'kind': 'text'},
            {'id': 'c2', 'group': 'g-lounge', 'name': 'Lounge', 'kind': 'voice'},
          ],
        }
      ],
      'groups': [
        {'group': 'g-books', 'name': 'Book Club'}
      ],
      'summary': '1 server and 1 group in common',
      'member_of': 'Member of Night Owls and Book Club',
    };

const nothing = {'servers': [], 'groups': [], 'summary': 'No servers or groups in common'};

/// The core's answer for someone we share nothing with: asked for a
/// message request's chat, with Signal's caution (InCommon::caution).
Json strangerInCommon(Map<String, dynamic> p) => {...nothing, if (p['request'] == true) 'caution': 'Review requests carefully.'};

class _MapSource extends FakeSource {
  _MapSource()
      : super(enabledView(), people: [
          {'aci': 'ada', 'name': 'Ada'}
        ]);

  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    if (method == 'groups_in_common') {
      calls.add((method, params));
      return params['member'] == 'ada' ? adaInCommon() : nothing;
    }
    return super.call(method, params);
  }
}

class _Guild extends Fake implements Guild {
  final calls = <(String, Map<String, dynamic>)>[];
  final _changes = StreamController<Map<String, dynamic>>.broadcast();
  @override
  Stream<Map<String, dynamic>> get changes => _changes.stream;
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    calls.add((method, params));
    return switch (method) {
      'groups_in_common' => params['member'] == 'ada' ? adaInCommon() : strangerInCommon(params),
      'profile' => {'name': params['member'] == 'ada' ? 'Ada' : 'Bo', 'profile_name': '', 'about': '', 'about_emoji': ''},
      'blocked' => <dynamic>[],
      _ => null,
    };
  }
}

/// The real store on a fake core, with where taps take us written down.
class _Store extends GuildStore {
  _Store(_Guild super.g) {
    me = 'me';
  }
  final opened = <(String, String?)>[];
  @override
  Future<void> jumpToChat(String group, {String? server}) async => opened.add((group, server));
  @override
  Future<void> selectServer(String id, {bool openFirst = false}) async => opened.add(('server', id));
}

/// A screen with a button that runs [open] with its context.
Widget host(void Function(BuildContext) open) => MaterialApp(
      home: Scaffold(body: Builder(builder: (ctx) => Center(child: TextButton(onPressed: () => open(ctx), child: const Text('open'))))),
    );

void main() {
  testWidgets('the friend map card: one line, then the list, and each entry opens', (tester) async {
    tester.view.physicalSize = const Size(1080, 2200);
    tester.view.devicePixelRatio = 2.5;
    addTearDown(tester.view.reset);
    final src = _MapSource();
    final opened = <(String?, String?)>[];
    await tester.pumpWidget(MaterialApp(home: FriendMapScreen(source: src, onOpen: (g, s) => opened.add((g, s)))));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));
    await tester.tap(find.text('81%'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 50));
    expect(src.calls.any((c) => c.$1 == 'groups_in_common' && c.$2['member'] == 'ada'), isTrue);
    // Compact: the count only.
    expect(find.text('1 server and 1 group in common'), findsOneWidget);
    expect(find.text('Night Owls'), findsNothing);
    await tester.tap(find.text('1 server and 1 group in common'));
    await tester.pump();
    expect(find.text('Night Owls'), findsOneWidget);
    expect(find.text('general'), findsOneWidget);
    expect(find.text('Lounge'), findsOneWidget);
    expect(find.text('Book Club'), findsOneWidget);
    expect(find.text('🦉'), findsOneWidget);
    expect(find.text('as Countess'), findsOneWidget);
    await tester.tap(find.text('general'));
    await tester.tap(find.text('Book Club'));
    // The server's own row: its first channel we share.
    await tester.tap(find.text('Night Owls'));
    expect(opened, [('g-general', 'srv-owls'), ('g-books', null), ('g-general', 'srv-owls')]);
    // Collapses again.
    await tester.tap(find.text('1 server and 1 group in common'));
    await tester.pump();
    expect(find.text('Book Club'), findsNothing);
    await tester.pumpWidget(const SizedBox());
    await tester.pump(const Duration(seconds: 7));
  });

  testWidgets('nothing for ourselves, and nothing when the core fails', (tester) async {
    var asked = 0;
    Future<dynamic> call(String m, Map<String, dynamic> p) async {
      asked++;
      return adaInCommon();
    }

    await tester.pumpWidget(MaterialApp(home: Scaffold(body: Column(children: [InCommonView(call: call, aci: 'me', me: 'me', onOpen: (_, __) {})]))));
    await tester.pump();
    expect(asked, 0);
    expect(find.byKey(const ValueKey('in-common')), findsNothing);
    await tester.pumpWidget(MaterialApp(
        home: Scaffold(
            body: Column(children: [
      InCommonView(call: (m, p) async => throw StateError('no core'), aci: 'ada', me: 'me', onOpen: (_, __) {}),
    ]))));
    await tester.pump();
    expect(find.byKey(const ValueKey('in-common')), findsNothing);
  });

  testWidgets('a 1:1 chat’s start: Signal’s Member of…, and the caution for a request with nothing in common', (tester) async {
    final opened = <(String?, String?)>[];
    final asked = <Map<String, dynamic>>[];
    Future<dynamic> call(String m, Map<String, dynamic> p) async {
      asked.add(p);
      return p['member'] == 'ada' ? adaInCommon() : strangerInCommon(p);
    }

    Widget intro(String aci, {bool request = false}) => MaterialApp(
            home: Scaffold(
                body: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
          InCommonView(
              key: ValueKey(aci),
              call: call,
              aci: aci,
              me: 'me',
              look: InCommonLook.memberOf,
              request: request,
              onOpen: (g, s) => opened.add((g, s))),
        ])));
    await tester.pumpWidget(intro('ada'));
    await tester.pump();
    expect(find.text('Member of Night Owls and Book Club'), findsOneWidget);
    expect(find.text('Book Club'), findsNothing);
    await tester.tap(find.text('Member of Night Owls and Book Club'));
    await tester.pump();
    await tester.tap(find.text('Lounge'));
    expect(opened, [('g-lounge', 'srv-owls')]);

    await tester.pumpWidget(intro('bo'));
    await tester.pump();
    expect(find.text('No servers or groups in common'), findsOneWidget);
    expect(find.text('Review requests carefully.'), findsNothing);
    expect(asked.last.containsKey('request'), isFalse);
    await tester.pumpWidget(intro('stranger', request: true));
    await tester.pump();
    expect(asked.last['request'], isTrue, reason: 'core is told it’s a request');
    expect(find.text('No servers or groups in common'), findsOneWidget);
    expect(find.text('Review requests carefully.'), findsOneWidget);
  });

  testWidgets('a request’s details say what its start says: the caution, from core', (tester) async {
    tester.view.physicalSize = const Size(1080, 2400);
    tester.view.devicePixelRatio = 2.5;
    addTearDown(tester.view.reset);
    final g = _Guild();
    final store = _Store(g);
    final stranger = {'kind': 'dm', 'peer': 'stranger', 'name': 'Stranger', 'group': 'dm-stranger', 'request': true};
    await tester.pumpWidget(host((ctx) => showChatMenu(ctx, store, stranger)));
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    final asked = g.calls.where((c) => c.$1 == 'groups_in_common').last.$2;
    expect(asked, {'member': 'stranger', 'request': true});
    expect(find.text('NO SERVERS OR GROUPS IN COMMON'), findsOneWidget);
    expect(find.text('Review requests carefully.'), findsOneWidget);

    // Accepted: no caution, and core isn't told it's a request.
    await tester.pumpWidget(const SizedBox()); // the last sheet goes with its app
    await tester.pumpWidget(host((ctx) => showChatMenu(ctx, store, {...stranger, 'request': false})));
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    expect(g.calls.where((c) => c.$1 == 'groups_in_common').last.$2, {'member': 'stranger'});
    expect(find.text('NO SERVERS OR GROUPS IN COMMON'), findsOneWidget);
    expect(find.text('Review requests carefully.'), findsNothing);
  });

  testWidgets('the profile sheet: the line opens the list; a tap closes the sheet and opens the chat', (tester) async {
    final g = _Guild();
    final store = _Store(g);
    await tester.pumpWidget(host((ctx) => showProfile(ctx, store, 'ada')));
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    expect(find.text('Message'), findsOneWidget);
    expect(find.text('1 server and 1 group in common'), findsOneWidget);
    await tester.tap(find.text('1 server and 1 group in common'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('general'));
    await tester.pumpAndSettle();
    expect(store.opened, [('g-general', 'srv-owls')]);
    expect(find.text('Message'), findsNothing, reason: 'the sheet closed');
    // Our own profile has none, and doesn't ask.
    final asked = g.calls.where((c) => c.$1 == 'groups_in_common').length;
    await tester.pumpWidget(host((ctx) => showProfile(ctx, store, 'me')));
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('in-common')), findsNothing);
    expect(g.calls.where((c) => c.$1 == 'groups_in_common').length, asked);
  });

  testWidgets('the member sheet in a server', (tester) async {
    tester.view.physicalSize = const Size(1080, 2400);
    tester.view.devicePixelRatio = 2.5;
    addTearDown(tester.view.reset);
    final store = _Store(_Guild());
    await tester.pumpWidget(host((ctx) => showMemberSheet(ctx, store, {'aci': 'ada', 'name': 'Ada', 'roles': <dynamic>[]})));
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    expect(find.text('1 server and 1 group in common'), findsOneWidget);
    await tester.tap(find.text('1 server and 1 group in common'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Book Club'));
    await tester.pumpAndSettle();
    expect(store.opened, [('g-books', null)]);
  });

  testWidgets('a 1:1 chat’s details list what we share; Note to Self has none', (tester) async {
    tester.view.physicalSize = const Size(1080, 2400);
    tester.view.devicePixelRatio = 2.5;
    addTearDown(tester.view.reset);
    final store = _Store(_Guild());
    final ada = {'kind': 'dm', 'peer': 'ada', 'name': 'Ada', 'group': 'dm-ada'};
    await tester.pumpWidget(host((ctx) => showChatMenu(ctx, store, ada)));
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    // Open from the start: no tap needed.
    expect(find.text('1 SERVER AND 1 GROUP IN COMMON'), findsOneWidget);
    expect(find.text('Night Owls'), findsOneWidget);
    expect(find.text('Book Club'), findsOneWidget);
    await tester.tap(find.text('Lounge'));
    await tester.pumpAndSettle();
    expect(store.opened, [('g-lounge', 'srv-owls')]);
    expect(find.text('Night Owls'), findsNothing, reason: 'the sheet closed');

    final self = {'kind': 'dm', 'peer': 'me', 'name': 'Note to Self', 'group': 'dm-me'};
    await tester.pumpWidget(host((ctx) => showChatMenu(ctx, store, self)));
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('in-common')), findsNothing);
    expect(find.textContaining('IN COMMON'), findsNothing);
  });
}
