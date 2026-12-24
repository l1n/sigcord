// Questions each app once asked alone are now asked on both, in core's
// words (guild_core::asks, through sg_pure): the phone's Unban, Unfollow,
// Stop following and Delete webhook, and the computer's Cancel and Delete
// Event. Cancel does nothing; the button does what it says. Core's words
// come from the host library (docs/design/shared-logic.md).
import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/admin.dart' show confirmUnfollow, showBans;
import 'package:signal_guilds/events.dart' show EventsScreen;
import 'package:signal_guilds/follows.dart' show ChannelFollowsScreen;
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/store.dart';
import 'package:signal_guilds/theme.dart' show Palette;
import 'package:signal_guilds/webhooks.dart' show WebhooksScreen;

class _Guild extends Fake implements Guild {
  final calls = <(String, Map<String, dynamic>)>[];
  final changesOut = StreamController<Map<String, dynamic>>.broadcast();
  @override
  Stream<Map<String, dynamic>> get changes => changesOut.stream;

  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    calls.add((method, params));
    switch (method) {
      case 'server_settings':
        return {
          'bans': [
            {'aci': 'linus', 'name': 'Linus'}
          ]
        };
      case 'channel_follows':
        return [
          {'id': 'f1', 'source': 'Night Owls #news', 'target': 'general', 'mine': true, 'by': 'You'}
        ];
      case 'webhooks':
        return [
          {
            'id': 'w1',
            'name': 'Deploys',
            'channel_name': 'general',
            'host_name': 'Ada',
            'base_url': 'https://x',
            'created_by_name': 'Ada',
            // Core's line, the computer's too.
            'line': 'Posts in #general · Hosted by Ada',
            'made_by': 'Made by Ada',
          }
        ];
      case 'webhook_hosts':
        return <dynamic>[];
    }
    return null;
  }

  int count(String method) => calls.where((c) => c.$1 == method).length;
}

class _Store extends GuildStore {
  _Store(_Guild super.g) {
    me = 'me';
    serverId = 'srv';
    tree = {
      'name': 'Night Owls',
      'can': {'manage_channels': true, 'manage_events': true},
      'caps': <String, dynamic>{},
    };
  }
}

Widget host(void Function(BuildContext) open) => MaterialApp(
      home: Scaffold(body: Builder(builder: (ctx) => Center(child: TextButton(onPressed: () => open(ctx), child: const Text('open'))))),
    );

void tall(WidgetTester tester) {
  tester.view.physicalSize = const Size(1080, 2400);
  tester.view.devicePixelRatio = 2.5;
  addTearDown(tester.view.reset);
}

FilledButton action(WidgetTester tester) => tester.widget<FilledButton>(find.byKey(const ValueKey('confirm-action')));

bool red(WidgetTester tester) => action(tester).style?.backgroundColor?.resolve({}) == Palette.dangerFill;

void main() {
  testWidgets('Unban asks core’s question (not red), and Cancel keeps the ban', (tester) async {
    tall(tester);
    final g = _Guild();
    final store = _Store(g);
    await tester.pumpWidget(host((ctx) => showBans(ctx, store)));
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    Future<void> ask() async {
      await tester.tap(find.widgetWithText(OutlinedButton, 'Unban'));
      await tester.pumpAndSettle();
      expect(find.text('Unban Linus?'), findsOneWidget);
      expect(find.text("Linus can be invited back to the server again. Unbanning doesn't add them back."), findsOneWidget);
      expect(red(tester), isFalse);
    }

    await ask();
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(g.count('unban'), 0);
    await ask();
    await tester.tap(find.byKey(const ValueKey('confirm-action')));
    await tester.pumpAndSettle();
    expect(g.calls.lastWhere((c) => c.$1 == 'unban').$2, {'server': 'srv', 'member': 'linus'});
  });

  testWidgets('Unfollow an opt-in channel asks core’s question', (tester) async {
    tall(tester);
    final g = _Guild();
    final store = _Store(g);
    await tester.pumpWidget(host((ctx) => confirmUnfollow(ctx, store, {'group': 'g1', 'id': 'c1', 'name': 'lfg', 'opt_in': true, 'following': true})));
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    expect(find.text('Unfollow #lfg?'), findsOneWidget);
    expect(red(tester), isFalse);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(g.count('follow_channel'), 0);
  });

  testWidgets('Stop following and Delete webhook ask core’s questions, red', (tester) async {
    tall(tester);
    final g = _Guild();
    final store = _Store(g);
    await tester.pumpWidget(MaterialApp(home: ChannelFollowsScreen(store: store, server: 'srv')));
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Stop following'));
    await tester.pumpAndSettle();
    expect(find.text('New posts from Night Owls #news stop coming into #general.'), findsOneWidget);
    expect(red(tester), isTrue);
    await tester.tap(find.byKey(const ValueKey('confirm-action')));
    await tester.pumpAndSettle();
    expect(g.calls.lastWhere((c) => c.$1 == 'remove_channel_follow').$2, {'server': 'srv', 'id': 'f1'});

    await tester.pumpWidget(MaterialApp(home: WebhooksScreen(key: const ValueKey('hooks'), store: store, server: 'srv')));
    await tester.pumpAndSettle();
    expect(find.text('Posts in #general · Hosted by Ada\nMade by Ada'), findsOneWidget, reason: 'core’s line');
    await tester.tap(find.byTooltip('Delete webhook'));
    await tester.pumpAndSettle();
    expect(find.text('Delete Deploys?'), findsOneWidget);
    expect(red(tester), isTrue);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(g.count('delete_webhook'), 0);
  });

  testWidgets('Cancel and Delete Event ask first, as the computer did', (tester) async {
    tall(tester);
    final g = _Guild();
    final store = _Store(g)
      ..events = [
        {'id': 'e1', 'name': 'Movie night', 'status': 'scheduled', 'start': DateTime(2030).millisecondsSinceEpoch, 'can_manage': true, 'creator_name': 'Ada'}
      ];
    Future<void> pick(String item) async {
      await tester.pumpWidget(MaterialApp(home: EventsScreen(key: ValueKey(item), store: store)));
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('Event Options'));
      await tester.pumpAndSettle();
      await tester.tap(find.text(item));
      await tester.pumpAndSettle();
    }

    await pick('Cancel Event');
    expect(find.text('Cancel Movie night? It stays in the list, marked cancelled, so people know.'), findsOneWidget);
    expect(red(tester), isFalse, reason: 'it stays listed');
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(g.count('cancel_event'), 0);

    await pick('Delete Event');
    expect(find.text("Delete Movie night? It's removed for everyone."), findsOneWidget);
    expect(red(tester), isTrue);
    await tester.tap(find.byKey(const ValueKey('confirm-action')));
    await tester.pumpAndSettle();
    expect(g.calls.lastWhere((c) => c.$1 == 'cancel_event').$2, {'server': 'srv', 'id': 'e1', 'delete': true});
  });
}
