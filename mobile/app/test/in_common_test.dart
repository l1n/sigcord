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

/// Someone who shares [n] plain groups with us, as core answers: more than
/// five rows and it's the first four, then "Show all".
Json groupsInCommon(int n, [String? query]) => {
      'servers': [],
      'groups': [
        for (var i = 0; i < n; i++)
          if (query == null || 'Group $i'.toLowerCase().contains(query.toLowerCase())) {'group': 'g$i', 'name': 'Group $i'}
      ],
      'few_servers': 0,
      'few_groups': n > 5 ? 4 : n,
      if (n > 5) 'show_all': 'Show all $n',
      'search': {'placeholder': 'Search servers and groups', 'empty': 'Nothing in common by that name.'},
      'summary': '$n groups in common',
      'member_of': 'Member of Group 0 and more',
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
  Future<void> selectServer(String id, {bool openFirst = false, String? open}) async => opened.add(('server', id));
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
    await tester.tap(find.byKey(const ValueKey('map-pin-ada')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('map-card-more')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('map-card-page')));
    await tester.pumpAndSettle();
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
    // Each leaves her page for the chat.
    await tester.tap(find.text('general'));
    await tester.pumpAndSettle();
    Future<void> again() async {
      await tester.tap(find.byKey(const ValueKey('map-card-page')));
      await tester.pumpAndSettle();
      await tester.tap(find.text('1 server and 1 group in common'));
      await tester.pump();
    }

    await again();
    await tester.tap(find.text('Book Club'));
    await tester.pumpAndSettle();
    // The server's own row: its first channel we share.
    await again();
    await tester.tap(find.text('Night Owls'));
    await tester.pumpAndSettle();
    expect(opened, [('g-general', 'srv-owls'), ('g-books', null), ('g-general', 'srv-owls')]);
    // Collapses again.
    await again();
    await tester.tap(find.text('1 server and 1 group in common'));
    await tester.pump();
    expect(find.text('Book Club'), findsNothing);
    await tester.pumpWidget(const SizedBox());
    await tester.pump(const Duration(seconds: 7));
  });

  for (final n in [0, 1, 5, 100]) {
    for (final look in InCommonLook.values) {
      testWidgets('$n in common, ${look.name}: a few, then the way to all of them', (tester) async {
        final opened = <(String?, String?)>[];
        await tester.pumpWidget(MaterialApp(
            home: Scaffold(
                body: Column(children: [
          InCommonView(
              call: (m, p) async => n == 0 ? strangerInCommon(p) : groupsInCommon(n, p['query'] as String?),
              aci: 'ada',
              look: look,
              request: true,
              onOpen: (g, s) => opened.add((g, s))),
        ]))));
        await tester.pumpAndSettle();
        if (n > 0 && look != InCommonLook.list) {
          await tester.tap(find.byKey(const ValueKey('in-common-row')));
          await tester.pumpAndSettle();
        }
        Finder groups() => find.byWidgetPredicate((w) => w.key is ValueKey && '${(w.key as ValueKey).value}'.startsWith('in-common-group-'));
        final all = find.text('Show all $n');
        expect(groups(), findsNWidgets(n > 5 ? 4 : n));
        expect(all, n > 5 ? findsOneWidget : findsNothing);
        // The caution is for nothing in common, never for a long list.
        expect(find.text('Review requests carefully.'), n == 0 && look != InCommonLook.compact ? findsOneWidget : findsNothing);
        if (n <= 5) return;
        await tester.tap(all);
        await tester.pumpAndSettle();
        final search = find.byKey(const ValueKey('in-common-search'));
        // A search waits for a pause in the typing.
        await tester.enterText(search, 'zz');
        await tester.pump(const Duration(milliseconds: 200));
        await tester.pumpAndSettle();
        expect(find.text('Nothing in common by that name.'), findsOneWidget);
        await tester.enterText(search, 'group 97');
        await tester.pump(const Duration(milliseconds: 200));
        await tester.pumpAndSettle();
        await tester.tap(find.text('Group 97'));
        await tester.pumpAndSettle();
        expect(opened, [('g97', null)]);
        expect(search, findsNothing, reason: 'the list closed');
      });
    }
  }

  testWidgets('the short card: Show all is in sight under a server full of channels', (tester) async {
    Future<dynamic> call(String m, Map<String, dynamic> p) async => {
          'servers': [
            for (var s = 0; s < 4; s++)
              {
                'id': 's$s',
                'name': 'Server $s',
                'few_channels': 5,
                'more_channels': '+9 more',
                'channels': [for (var c = 0; c < 14; c++) {'group': 's$s-c$c', 'name': 'c$c', 'kind': 'text'}],
              }
          ],
          'groups': [for (var g = 0; g < 67; g++) {'group': 'g$g', 'name': 'Group $g'}],
          'few_servers': 4,
          'few_groups': 0,
          'show_all': 'Show all 71',
          'summary': '4 servers and 67 groups in common',
          'search': {'placeholder': 'Search', 'empty': 'None'},
        };
    await tester.pumpWidget(MaterialApp(
        home: Scaffold(body: InCommonView(call: call, aci: 'ada', look: InCommonLook.compact, onOpen: (_, __) {}))));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('in-common-row')));
    await tester.pumpAndSettle();
    expect(find.text('Show all 71').hitTestable(), findsOneWidget);
    expect(tester.getSize(find.byKey(const ValueKey('in-common'))).height, lessThan(340));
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
