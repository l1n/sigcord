// The phone's pickers draw core's lengths (guild_core::choices, through
// sg_pure), as the computer's menus do: a mute and the notification
// levels, a 1:1 chat's disappearing timer and AutoMod's time-out (a
// member's Time Out is in admin_view_test.dart). Each used to be a
// list of the phone's own, cased and worded differently ("For 1 hour",
// "For 1 minute"). A length set elsewhere is one of them, named by core.
// Against a fake core; the lists come from the host library.
import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/automod.dart' show showAutomod;
import 'package:signal_guilds/dms.dart' show showChatMenu, showDisappearing;
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/notify_menu.dart' show showNotifyMenu;
import 'package:signal_guilds/pure.dart';
import 'package:signal_guilds/store.dart';

class _Guild extends Fake implements Guild {
  final calls = <(String, Map<String, dynamic>)>[];
  Json settings = const {};
  Json notify = const {'level': 'default', 'muted': false, 'forever': false};
  final changesOut = StreamController<Map<String, dynamic>>.broadcast();
  @override
  Stream<Map<String, dynamic>> get changes => changesOut.stream;

  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    calls.add((method, params));
    switch (method) {
      case 'notify_setting':
        return notify;
      case 'server_settings':
        return settings;
      case 'automod_presets':
        return <dynamic>[];
      case 'groups_in_common':
        return {'servers': [], 'groups': [], 'summary': 'No servers or groups in common'};
      case 'blocked':
        return <dynamic>[];
    }
    return null;
  }

  @override
  Future<dynamic> callApart(String method, [Map<String, dynamic> params = const {}]) => call(method, params);
}

class _Store extends GuildStore {
  _Store(_Guild super.g) {
    me = 'me';
    serverId = 's1';
    tree = {'name': 'Owls', 'categories': <dynamic>[], 'permissions': <dynamic>[], 'can': <String, dynamic>{}, 'caps': <String, dynamic>{}};
    members = {'roles': <dynamic>[], 'members': <dynamic>[]};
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

List<String> labels(List<Map<String, dynamic>> choices) => [for (final c in choices) c['label'] as String];

void main() {
  testWidgets('Mute draws core’s lengths, and one mutes for that long', (tester) async {
    tall(tester);
    final g = _Guild();
    final store = _Store(g);
    await tester.pumpWidget(host((ctx) => showNotifyMenu(ctx, store, target: 'g1', place: {'kind': 'text'})));
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    // Core's rows: Mute Channel's lengths and Notification Settings'
    // levels are each a page, as on the computer.
    expect(find.text('Mute Channel'), findsOneWidget);
    expect(find.text('Notification Settings'), findsOneWidget);
    expect(find.text('For 1 Hour'), findsNothing, reason: 'its page holds them');
    await tester.tap(find.text('Notification Settings'));
    await tester.pumpAndSettle();
    // Core's levels, cased as Discord and the computer case them.
    for (final l in ['Use Server Default', 'All Messages', 'Only @mentions', 'Nothing']) {
      expect(find.text(l), findsOneWidget, reason: l);
    }
    expect(find.text('A mention still notifies while muted, but not with Nothing.'), findsOneWidget);
    await tester.tapAt(const Offset(10, 10));
    await tester.pumpAndSettle();
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Mute Channel'));
    await tester.pumpAndSettle();
    expect(find.text('Mute Channel'), findsOneWidget, reason: 'the page’s title');
    final mutes = labels(Pure.muteChoices());
    expect(mutes, ['For 15 Minutes', 'For 1 Hour', 'For 3 Hours', 'For 8 Hours', 'For 24 Hours', 'Until I turn it back on'], reason: 'Discord’s, as the computer’s');
    for (final m in mutes) {
      expect(find.text(m), findsOneWidget);
    }
    final before = DateTime.now().millisecondsSinceEpoch;
    await tester.tap(find.text('For 1 Hour'));
    await tester.pumpAndSettle();
    final set = g.calls.lastWhere((c) => c.$1 == 'set_notify').$2;
    expect(set['forever'], false);
    expect((set['muted_until'] as int) - before, inInclusiveRange(3600 * 1000 - 1000, 3600 * 1000 + 5000));
  });

  testWidgets('muted: core’s Unmute, cased as Discord’s menus, and until when', (tester) async {
    tall(tester);
    final g = _Guild()..notify = {'level': 'mentions', 'muted': true, 'forever': true};
    final store = _Store(g);
    await tester.pumpWidget(host((ctx) => showNotifyMenu(ctx, store, target: 'g1', place: {'kind': 'text'})));
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    expect(find.text('Unmute Channel'), findsOneWidget, reason: 'not “Unmute channel”');
    expect(find.text('Muted until you turn it back on'), findsOneWidget);
    expect(find.text('Mute Channel'), findsNothing, reason: 'only Unmute while muted, as Discord’s menu');
    expect(find.text('For 1 Hour'), findsNothing);
    await tester.tap(find.text('Unmute Channel'));
    await tester.pumpAndSettle();
    expect(g.calls.lastWhere((c) => c.$1 == 'set_notify').$2['level'], 'mentions', reason: 'its level kept');
  });

  testWidgets('a group with no server to follow: All Messages is on', (tester) async {
    tall(tester);
    final store = _Store(_Guild());
    await tester.pumpWidget(host((ctx) => showNotifyMenu(ctx, store, target: 'g-family', place: {'kind': 'group'})));
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    expect(find.text('Mute Group'), findsOneWidget);
    await tester.tap(find.text('Notification Settings'));
    await tester.pumpAndSettle();
    expect(find.text('Use Server Default'), findsNothing);
    final all = tester.widget<RadioListTile<String>>(find.widgetWithText(RadioListTile<String>, 'All Messages'));
    expect(all.value, 'all');
    expect(RadioGroup.maybeOf<String>(tester.element(find.text('All Messages')))?.groupValue, 'all');
  });

  testWidgets('the disappearing timer: core’s choices, one set elsewhere among them, and its name in the chat’s menu', (tester) async {
    tall(tester);
    final g = _Guild();
    final store = _Store(g)
      ..channel = {'kind': 'dm', 'group': 'g-ada', 'name': 'Ada', 'disappearing': 2 * 86400};
    await tester.pumpWidget(host((ctx) => showDisappearing(ctx, store)));
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    final order = ['Off', '4 weeks', '1 week', '2 days', '1 day', '8 hours', '1 hour', '5 minutes', '30 seconds'];
    for (final t in order) {
      expect(find.text(t), findsOneWidget, reason: t);
    }
    // Longest first, as Signal's own apps list them (core's order).
    final ys = [for (final t in order) tester.getTopLeft(find.text(t)).dy];
    expect(ys, [...ys]..sort(), reason: 'drawn in core’s order: $order');
    await tester.tap(find.text('8 hours'));
    await tester.pumpAndSettle();
    expect(g.calls.lastWhere((c) => c.$1 == 'set_dm_timer').$2['seconds'], 8 * 3600);

    // The chat's menu names the timer as the list does: "2 days", not "2d".
    await tester.pumpWidget(const SizedBox());
    await tester.pumpWidget(host((ctx) => showChatMenu(ctx, store, {'kind': 'dm', 'peer': 'ada', 'name': 'Ada', 'group': 'g-ada', 'can_set_timer': true, 'disappearing': 2 * 86400})));
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    expect(find.text('2 days'), findsOneWidget);
    await tester.pumpWidget(const SizedBox());
    await tester.pumpWidget(host((ctx) => showChatMenu(ctx, store, {'kind': 'dm', 'peer': 'ada', 'name': 'Ada', 'group': 'g-ada', 'can_set_timer': true})));
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    expect(find.descendant(of: find.widgetWithText(ListTile, 'Disappearing messages'), matching: find.text('Off')), findsOneWidget);
  });

  testWidgets('AutoMod’s time-out: core’s lengths, Discord’s words, and one set elsewhere kept', (tester) async {
    tall(tester);
    final g = _Guild()..settings = {'automod_timeout_secs': 7200};
    final store = _Store(g);
    await tester.pumpWidget(host((ctx) => showAutomod(ctx, store)));
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    await tester.scrollUntilVisible(find.text('Time out the sender for'), 300, scrollable: find.byType(Scrollable).first);
    await tester.pumpAndSettle();
    final field = find.ancestor(of: find.text('Time out the sender for'), matching: find.byType(DropdownButtonFormField<int?>));
    expect(find.descendant(of: field, matching: find.text('2 hours')), findsOneWidget, reason: 'the one set elsewhere, named by core');
    await tester.tap(field);
    await tester.pumpAndSettle();
    for (final t in labels(Pure.automodTimeoutChoices(7200))) {
      expect(find.text(t), findsWidgets, reason: t);
    }
    expect(labels(Pure.automodTimeoutChoices(null)), ['Off', '60 secs', '5 mins', '10 mins', '1 hour', '1 day', '1 week']);
    await tester.tap(find.text('10 mins').last);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(g.calls.lastWhere((c) => c.$1 == 'set_automod_actions').$2['timeout_secs'], 600);
  });
}
