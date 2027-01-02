// A server's admin views drawn from core's answers (guild-core's
// admin_view.rs, through guild-ffi's admin.rs): a member's sheet offers
// exactly member_actions, the role editor greys what we can't give, the
// member list draws core's badge and line, the settings follow `caps`, and
// the audit log is core's words. The core here is a fake that answers as
// the real one would; the audit log's groups come through sg_pure.
import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/admin.dart' show showMemberSheet, showRoleEditor, showServerMenu;
import 'package:signal_guilds/audit.dart' show AuditLogScreen;
import 'package:signal_guilds/members.dart' show MemberPanel;
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/store.dart';
import 'package:signal_guilds/theme.dart' show Palette;

import 'person_rows.dart';

class _Guild extends Fake implements Guild {
  final calls = <(String, Map<String, dynamic>)>[];
  Json actions = const {};
  Json editor = const {};
  List<Json> audit = const [];
  final changesOut = StreamController<Map<String, dynamic>>.broadcast();
  @override
  Stream<Map<String, dynamic>> get changes => changesOut.stream;

  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    calls.add((method, params));
    switch (method) {
      case 'member_actions':
        return withRows(actions);
      case 'role_editor':
        return editor;
      case 'audit_log':
        return audit;
      case 'groups_in_common':
        return {'servers': [], 'groups': [], 'summary': 'No servers or groups in common'};
      case 'profile':
        return {'name': 'Linus', 'profile_name': '', 'about': '', 'about_emoji': ''};
      case 'blocked':
        return <dynamic>[];
      case 'members':
        return {'sections': <dynamic>[]};
    }
    return null;
  }
}

class _Store extends GuildStore {
  _Store(_Guild super.g) {
    me = 'me';
    serverId = 'srv';
    tree = {'name': 'Night Owls', 'can': <String, dynamic>{}, 'caps': <String, dynamic>{}};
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

Json role(String id, String name, {bool has = false, bool toggle = false}) =>
    {'id': id, 'name': name, 'color': 0, 'emoji': null, 'has': has, 'toggle': toggle};

/// A member's rows' words, as member_actions gives them (menu_words'
/// member_labels: Discord's, naming them).
Json labels(String name) => {
      'time_out': 'Time Out $name',
      'remove_timeout': 'Remove Timeout',
      'kick': 'Kick $name',
      'ban': 'Ban $name',
      'nickname': 'Change Nickname',
      'transfer': 'Transfer Ownership',
    };

void main() {
  testWidgets('a member’s sheet offers what core says, and only that', (tester) async {
    tall(tester);
    final g = _Guild()
      ..actions = {
        'aci': 'linus',
        'me': false,
        'nickname': true,
        'kick': true,
        'ban': false,
        'timeout': true,
        'untimeout': false,
        'transfer': false,
        'roles': [role('mod', 'Moderator', has: true), role('vip', 'VIP', toggle: true)],
        'kick_confirm': {'title': 'Kick Linus from Night Owls?', 'body': 'A new invite brings them back.', 'action': 'Kick'},
        'labels': labels('Linus'),
      };
    final store = _Store(g);
    await tester.pumpWidget(host((ctx) => showMemberSheet(ctx, store, {'aci': 'linus', 'name': 'Linus', 'roles': <dynamic>[]})));
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    expect(g.calls.firstWhere((c) => c.$1 == 'member_actions').$2, {'server': 'srv', 'member': 'linus'});
    // Core's words for each row, Discord's.
    expect(find.text('Change Nickname'), findsOneWidget);
    expect(find.text('Kick Linus'), findsOneWidget);
    expect(find.text('Time Out Linus'), findsOneWidget);
    expect(find.text('Ban Linus'), findsNothing, reason: 'core said no');
    expect(find.text('Remove Timeout'), findsNothing);
    expect(find.text('Transfer Ownership'), findsNothing);
    // Their role, shown but fixed; one we may give.
    final chips = tester.widgetList<FilterChip>(find.byType(FilterChip)).toList();
    expect(chips.map((c) => (c.selected, c.onSelected != null)), [(true, false), (false, true)]);
    await tester.tap(find.byType(FilterChip).last);
    await tester.pumpAndSettle();
    expect(g.calls.lastWhere((c) => c.$1 == 'set_role').$2, {'server': 'srv', 'member': 'linus', 'role': 'vip', 'on': true});
  });

  testWidgets('Kick asks core’s question first, and Cancel does nothing', (tester) async {
    tall(tester);
    final g = _Guild()
      ..actions = {
        'aci': 'linus',
        'kick': true,
        'roles': const [],
        // An older core's question: no reason asked, none sent.
        'kick_confirm': {'title': 'Kick Linus from Night Owls?', 'body': 'A new invite brings them back.', 'action': 'Kick'},
        'labels': labels('Linus'),
      };
    final store = _Store(g);
    Future<void> openAndKick() async {
      await tester.pumpWidget(host((ctx) => showMemberSheet(ctx, store, {'aci': 'linus', 'name': 'Linus', 'roles': <dynamic>[]})));
      await tester.tap(find.text('open'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Kick Linus'));
      await tester.pumpAndSettle();
      expect(find.text('Kick Linus from Night Owls?'), findsOneWidget);
      expect(find.text('A new invite brings them back.'), findsOneWidget);
    }

    await openAndKick();
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(g.calls.where((c) => c.$1 == 'kick'), isEmpty);
    await openAndKick();
    expect(find.byKey(const ValueKey('reason')), findsNothing);
    await tester.tap(find.widgetWithText(FilledButton, 'Kick'));
    await tester.pumpAndSettle();
    expect(g.calls.lastWhere((c) => c.$1 == 'kick').$2, {'server': 'srv', 'member': 'linus'});
  });

  // Core's Reason field, as member_actions gives it.
  const field = {'label': 'Reason', 'placeholder': 'Optional: shown in the audit log', 'hint': 'Everyone’s app gets it.', 'max': 512};

  testWidgets('Ban takes an optional reason, sent with it', (tester) async {
    tall(tester);
    final g = _Guild()
      ..actions = {
        'aci': 'linus',
        'ban': true,
        'roles': const [],
        'ban_confirm': {'title': 'Ban Linus from Night Owls?', 'body': 'Their messages stay.', 'action': 'Ban', 'reason': field},
        'labels': labels('Linus'),
      };
    final store = _Store(g);
    Future<void> openAndAsk() async {
      await tester.pumpWidget(host((ctx) => showMemberSheet(ctx, store, {'aci': 'linus', 'name': 'Linus', 'roles': <dynamic>[]})));
      await tester.tap(find.text('open'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Ban Linus'));
      await tester.pumpAndSettle();
      expect(find.text('Ban Linus from Night Owls?'), findsOneWidget);
    }

    await openAndAsk();
    // Core's words and limit on the box.
    expect(find.text('Reason'), findsOneWidget);
    expect(find.text('Everyone’s app gets it.'), findsOneWidget);
    expect(tester.widget<TextField>(find.byKey(const ValueKey('reason'))).maxLength, 512);
    await tester.enterText(find.byKey(const ValueKey('reason')), 'spamming invite links');
    await tester.tap(find.widgetWithText(FilledButton, 'Ban'));
    await tester.pumpAndSettle();
    expect(g.calls.lastWhere((c) => c.$1 == 'ban').$2, {'server': 'srv', 'member': 'linus', 'reason': 'spamming invite links'});
    // Left empty: none sent. Cancelled: nothing at all.
    await openAndAsk();
    await tester.tap(find.widgetWithText(FilledButton, 'Ban'));
    await tester.pumpAndSettle();
    expect(g.calls.lastWhere((c) => c.$1 == 'ban').$2, {'server': 'srv', 'member': 'linus'});
    final bans = g.calls.where((c) => c.$1 == 'ban').length;
    await openAndAsk();
    await tester.enterText(find.byKey(const ValueKey('reason')), 'never mind');
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(g.calls.where((c) => c.$1 == 'ban').length, bans);
  });

  testWidgets('Time Out has the reason box above its lengths', (tester) async {
    tall(tester);
    final g = _Guild()
      ..actions = {'aci': 'linus', 'timeout': true, 'roles': const [], 'timeout_reason': field, 'labels': labels('Linus')};
    final store = _Store(g);
    await tester.pumpWidget(host((ctx) => showMemberSheet(ctx, store, {'aci': 'linus', 'name': 'Linus', 'roles': <dynamic>[]})));
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Time Out Linus'));
    await tester.pumpAndSettle();
    expect(find.text('Reason'), findsOneWidget);
    // Core's lengths (Pure.timeoutChoices), Discord's words, as the computer's menu.
    for (final t in ['60 Seconds', '5 Minutes', '10 Minutes', '1 Hour', '1 Day', '1 Week']) {
      expect(find.text(t), findsOneWidget, reason: t);
    }
    await tester.enterText(find.byKey(const ValueKey('reason')), 'cool off');
    final before = DateTime.now().millisecondsSinceEpoch;
    await tester.tap(find.text('1 Hour'));
    await tester.pumpAndSettle();
    final call = g.calls.lastWhere((c) => c.$1 == 'timeout_member').$2;
    expect((call['member'], call['reason'], call['until'] is int), ('linus', 'cool off', true));
    expect((call['until'] as int) - before, inInclusiveRange(3600 * 1000 - 1000, 3600 * 1000 + 5000), reason: 'an hour from now');
  });

  testWidgets('above us: no actions, no roles to change', (tester) async {
    tall(tester);
    final g = _Guild()..actions = {'aci': 'ada', 'me': false, 'roles': [role('admin', 'Admin', has: true)], 'labels': labels('Ada')};
    final store = _Store(g);
    await tester.pumpWidget(host((ctx) => showMemberSheet(ctx, store, {'aci': 'ada', 'name': 'Ada', 'roles': <dynamic>[]})));
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    for (final t in ['Change Nickname', 'Kick Ada', 'Ban Ada', 'Time Out Ada']) {
      expect(find.text(t), findsNothing, reason: t);
    }
    expect(tester.widget<FilterChip>(find.byType(FilterChip)).onSelected, isNull);
  });

  testWidgets('the role editor: core’s words and defaults, and what we can’t give greyed', (tester) async {
    tall(tester);
    final g = _Guild()
      ..editor = {
        'editable': true,
        'permissions': [
          {'key': 'send_messages', 'label': 'Send Messages', 'on': true, 'can_change': true},
          {'key': 'moderate_members', 'label': 'Time Out Members', 'on': false, 'can_change': true},
          {'key': 'administrator', 'label': 'Administrator', 'on': false, 'can_change': false},
        ],
        'delete': null,
      };
    final store = _Store(g);
    await tester.pumpWidget(host((ctx) => showRoleEditor(ctx, store)));
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    FilterChip chip(String label) => tester.widget<FilterChip>(find.widgetWithText(FilterChip, label));
    expect(chip('Send Messages').selected, isTrue, reason: 'a new role starts with core’s defaults');
    expect(chip('Time Out Members').onSelected, isNotNull);
    expect(chip('Administrator').onSelected, isNull, reason: 'we don’t hold it');
    await tester.enterText(find.widgetWithText(TextField, 'Role name'), 'Helpers');
    await tester.tap(find.text('Time Out Members'));
    await tester.pump();
    await tester.tap(find.text('Create'));
    await tester.pumpAndSettle();
    final made = g.calls.firstWhere((c) => c.$1 == 'create_role').$2;
    expect(made['name'], 'Helpers');
    expect(made['permissions'], ['send_messages', 'moderate_members']);
  });

  testWidgets('deleting a role says what core says it does', (tester) async {
    tall(tester);
    final g = _Guild()
      ..editor = {
        'editable': true,
        'permissions': const [],
        'delete': {
          'holders': 1,
          'orphaned': ['#vip'],
          'confirm': {
            'title': 'Delete Role',
            'body': 'Are you sure you want to delete the VIP role? 1 member will lose it. This can’t be undone. Only administrators will still see #vip.',
            'action': 'Delete Role',
            'danger': true,
          },
        },
      };
    final store = _Store(g);
    Future<void> open() async {
      await tester.pumpWidget(host((ctx) => showRoleEditor(ctx, store, role: {'id': 'vip', 'name': 'VIP', 'color': 0})));
      await tester.tap(find.text('open'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Delete'));
      await tester.pumpAndSettle();
    }

    // The question that comes with the editor, its button red; Cancel
    // deletes nothing.
    await open();
    expect(find.textContaining('Only administrators will still see #vip.', findRichText: true), findsOneWidget);
    final button = tester.widget<FilledButton>(find.byKey(const ValueKey('confirm-action')));
    expect(button.style?.backgroundColor?.resolve({}), Palette.dangerFill);
    expect(find.descendant(of: find.byKey(const ValueKey('confirm-action')), matching: find.text('Delete Role')), findsOneWidget);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(g.calls.where((c) => c.$1 == 'delete_role'), isEmpty);

    await open();
    await tester.tap(find.byKey(const ValueKey('confirm-action')));
    await tester.pumpAndSettle();
    expect(g.calls.where((c) => c.$1 == 'delete_role').single.$2, {'server': store.serverId, 'role': 'vip'});
  });

  testWidgets('the member list: core’s sections, badge and line; Invite only for who may invite', (tester) async {
    Json list() => {
        'sections': [
          {
            'title': 'Members',
            'members': [
              {'aci': 'ada', 'name': 'Ada', 'presence': 'online', 'badge_emoji': '🛡', 'sub_line': 'Moderator · sigcord'},
            ],
          },
          {
            'title': 'Offline',
            'members': [
              {'aci': 'linus', 'name': 'Linus', 'presence': 'offline', 'sub_line': 'Signal app'},
            ],
          },
        ],
        'roles': const [],
      };
    final store = _Store(_Guild())..members = list();
    await tester.pumpWidget(MaterialApp(home: Scaffold(body: MemberPanel(store: store))));
    await tester.pump();
    expect(find.text('OFFLINE — 1'), findsOneWidget);
    expect(find.text('Moderator · sigcord'), findsOneWidget);
    expect(find.text('Signal app'), findsOneWidget);
    expect(find.byTooltip('Invite'), findsNothing);
    final inviter = _Store(_Guild())
      ..members = list()
      ..tree = {
        'name': 'Night Owls',
        'can': {'invite': true}
      };
    await tester.pumpWidget(MaterialApp(home: Scaffold(body: MemberPanel(key: const ValueKey('inviter'), store: inviter))));
    await tester.pump();
    expect(find.byTooltip('Invite'), findsOneWidget);
    // The avatars' pending loads.
    await tester.pumpWidget(const SizedBox());
    await tester.pump(const Duration(seconds: 5));
  });

  testWidgets('the server menu shows the settings core’s caps allow', (tester) async {
    tall(tester);
    final store = _Store(_Guild());
    store.tree = {
      ...store.tree!,
      'can': {'manage_channels': false},
      'caps': {'audit': true, 'bans': true, 'roles': false, 'overview': false, 'settings': true},
    };
    await tester.pumpWidget(host((ctx) => showServerMenu(ctx, store)));
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    // Core's page names, Discord's (the computer's tabs).
    expect(find.text('Audit Log'), findsOneWidget);
    expect(find.text('Bans'), findsOneWidget);
    expect(find.text('Roles'), findsNothing);
    // Some page of it is ours (core's caps.settings), not the overview.
    expect(find.text('Server Settings'), findsOneWidget);
    expect(find.text('Name, description and icon'), findsNothing);
    expect(find.text('Invite People'), findsNothing);
  });

  testWidgets('the audit log: core’s words, and its groups to filter by', (tester) async {
    // Wide enough for every group's chip.
    tester.view.physicalSize = const Size(2400, 1200);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final g = _Guild()
      ..audit = [
        {
          'kind': 'member_kick',
          'by_name': 'Ada',
          'at': 1,
          'line': [
            {'text': 'Ada', 'bold': true},
            {'text': ' kicked ', 'bold': false},
            {'text': 'Linus', 'bold': true},
            {'text': ': spamming invite links', 'bold': false}
          ],
          'detail_label': '',
          'group': 'members'
        },
        {
          'kind': 'webhook_create',
          'by_name': 'Owner',
          'at': 2,
          'line': [
            {'text': 'Owner', 'bold': true},
            {'text': ' created webhook ', 'bold': false},
            {'text': 'CI bot', 'bold': true}
          ],
          'detail_label': 'In #general',
          'group': 'integrations'
        },
      ];
    final store = _Store(g);
    await tester.pumpWidget(MaterialApp(home: AuditLogScreen(store: store)));
    await tester.pumpAndSettle();
    expect(find.text('In #general'), findsOneWidget);
    expect(find.textContaining('kicked'), findsWidgets);
    // The reason ends the kick's line, in core's words.
    expect(find.textContaining(': spamming invite links', findRichText: true), findsOneWidget);
    // Core's words, and every one of its groups in its order, as the
    // computer's filter lists them.
    expect(find.text('Audit Log'), findsOneWidget);
    final chips = tester.widgetList<ChoiceChip>(find.byType(ChoiceChip)).map((c) => (c.label as Text).data).toList();
    expect(chips.take(4), ['All Actions', 'Server', 'Channels', 'Roles']);
    Future<void> pick(String chip) async {
      await tester.tap(find.text(chip));
      await tester.pumpAndSettle();
    }

    // A kind with nothing in it says so, in core's words.
    await pick('Roles');
    expect(find.text('Nothing of that kind yet.'), findsOneWidget);
    await pick('Integrations');
    expect(find.text('In #general'), findsOneWidget);
    expect(find.textContaining('kicked'), findsNothing);
  });

  testWidgets('an empty audit log says what shows up there', (tester) async {
    final store = _Store(_Guild());
    await tester.pumpWidget(MaterialApp(home: AuditLogScreen(store: store)));
    await tester.pumpAndSettle();
    expect(find.text('Nothing yet. Changes to the server, its channels, roles and members show up here.'), findsOneWidget);
  });
}
