// A plain Signal group's menu rows, its settings and Add people
// (plain_group.dart), and built-in slash commands (slash_builtin.dart),
// drawn from what core answers: only what we may do is offered, the
// hard-to-undo ones ask first, and nothing is sent until they're answered.
// Against fakes.
import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/commands.dart' show CommandSuggestions;
import 'package:signal_guilds/dms.dart' show showChatMenu;
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/plain_group.dart';
import 'package:signal_guilds/slash_builtin.dart';
import 'package:signal_guilds/store.dart';

Json confirm(String title, String action) => {'title': title, 'body': '$title?', 'action': action, 'danger': true};

Json member(String aci, String name, {bool admin = false, bool me = false, bool ours = true}) => {
      'aci': aci,
      'name': name,
      'admin': admin,
      'me': me,
      'can_remove': ours && !me,
      'can_make_admin': ours && !me && !admin,
      'can_remove_admin': ours && !me && admin,
      if (ours && !me) 'remove': confirm('Remove $name', 'Remove'),
      if (ours && !me && admin) 'remove_admin': confirm('Remove $name as an admin', 'Remove as admin'),
    };

/// Family, as core's view has it: ours to run (admin) or not.
Json family({required bool admin, bool link = false}) => {
      'group': 'g-family',
      'title': 'Family',
      'description': 'Sunday dinners',
      'photo': '',
      'member_line': '3 members',
      'powers': {'admin': admin, 'edit_details': admin, 'add': admin},
      'members': [
        member('me', 'You', admin: admin, me: true),
        member('linus', 'Linus', admin: true, ours: admin),
        member('ada', 'Ada', ours: admin),
      ],
      'invited': <dynamic>[],
      'requesting': admin
          ? [
              {'aci': 'dee', 'name': 'Dee', 'admin': false, 'me': false, 'can_remove': false, 'can_make_admin': false, 'can_remove_admin': false}
            ]
          : <dynamic>[],
      'link': {
        'on': link,
        'approval': false,
        'url': link && admin ? 'https://signal.group/#x' : '',
        'can_change': admin,
        'line': link ? 'On' : 'Off',
        'reset': confirm('Reset the group link', 'Reset link'),
      },
      'permissions': [
        for (final (k, t) in const [('add_members', 'Add members'), ('edit_details', 'Edit group info'), ('send_messages', 'Send messages')])
          {
            'key': k,
            'title': t,
            'description': '',
            'value': 'admins',
            'label': 'Only admins',
            'can_change': admin,
            // Core's answers, in Signal's words (plain_group::who_may_choices).
            'choices': [
              {'value': 'members', 'label': 'All members', 'on': false},
              {'value': 'admins', 'label': 'Only admins', 'on': true},
            ],
          }
      ],
      'leave': confirm('Leave group', 'Leave'),
      'leave_first': '',
    };

class _Guild extends Fake implements Guild {
  _Guild(this.view);
  Json? view;
  final calls = <(String, Map<String, dynamic>)>[];
  Json Function(Map<String, dynamic>)? command;
  final changesOut = StreamController<Map<String, dynamic>>.broadcast();
  @override
  Stream<Map<String, dynamic>> get changes => changesOut.stream;

  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    calls.add((method, params));
    switch (method) {
      case 'plain_group':
        if (view == null) throw Exception('not a plain group');
        return view;
      case 'plain_group_candidates':
        return [
          {'aci': 'grace', 'label': 'Grace', 'name': 'Grace'}
        ];
      case 'add_to_group':
        return 'Added Grace to Family.';
      case 'groups_in_common':
        return {'servers': [], 'groups': [], 'summary': 'No servers or groups in common'};
      case 'run_command':
        return command?.call(params);
    }
    return null;
  }

  @override
  Future<dynamic> callApart(String method, [Map<String, dynamic> params = const {}]) => call(method, params);

  Iterable<Map<String, dynamic>> sent(String method) => calls.where((c) => c.$1 == method).map((c) => c.$2);
}

class _Store extends GuildStore {
  _Store(_Guild super.g) {
    me = 'me';
    serverId = 'home';
    tree = {'name': 'Signal', 'permissions': <dynamic>[], 'can': <String, dynamic>{}, 'caps': <String, dynamic>{}};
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

void main() {
  testWidgets('a plain group’s menu: Invite people, Copy group link and Group settings; a 1:1 has none', (tester) async {
    tall(tester);
    final g = _Guild(family(admin: true, link: true));
    final store = _Store(g);
    Future<void> menu(Json ch) async {
      await tester.pumpWidget(const SizedBox());
      await tester.pumpWidget(host((ctx) => showChatMenu(ctx, store, ch)));
      await tester.tap(find.text('open'));
      await tester.pumpAndSettle();
    }

    await menu({'kind': 'group', 'name': 'Family', 'group': 'g-family'});
    expect(find.text('Invite people'), findsOneWidget);
    expect(find.text('Copy group link'), findsOneWidget);
    expect(find.text('Group settings'), findsOneWidget);
    // Not an admin, link off: only the settings (to read).
    g.view = family(admin: false);
    await menu({'kind': 'group', 'name': 'Family', 'group': 'g-family'});
    expect(find.text('Invite people'), findsNothing);
    expect(find.text('Copy group link'), findsNothing);
    expect(find.text('Group settings'), findsOneWidget);
    // A 1:1 chat: no group rows at all.
    await menu({'kind': 'dm', 'peer': 'ada', 'name': 'Ada', 'group': 'g-ada'});
    expect(find.text('Group settings'), findsNothing);
    expect(find.text('Invite people'), findsNothing);
  });

  testWidgets('group settings: Remove asks first, the link and requests act at once', (tester) async {
    tall(tester);
    final g = _Guild(family(admin: true));
    final store = _Store(g);
    await tester.pumpWidget(MaterialApp(home: GroupSettingsScreen(store: store, group: 'g-family')));
    await tester.pumpAndSettle();
    expect(find.text('Family'), findsOneWidget);
    expect(find.text('3 members'), findsOneWidget);

    // Ada's row: her actions, and Remove asks core's question.
    await tester.tap(find.byKey(const ValueKey('person-ada')));
    await tester.pumpAndSettle();
    expect(find.text('Make admin'), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('member-remove')));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('confirm-action')), findsOneWidget, reason: 'it asks first');
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(g.sent('remove_from_group'), isEmpty, reason: 'cancelled: nothing sent');
    await tester.tap(find.byKey(const ValueKey('person-ada')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('member-remove')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('confirm-action')));
    await tester.pumpAndSettle();
    expect(g.sent('remove_from_group'), [
      {'group': 'g-family', 'member': 'ada'}
    ]);

    // Linus is an admin: removing that asks too.
    await tester.tap(find.byKey(const ValueKey('person-linus')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('member-remove-admin')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('confirm-action')));
    await tester.pumpAndSettle();
    expect(g.sent('set_group_admin'), [
      {'group': 'g-family', 'member': 'linus', 'on': false}
    ]);

    // Dee asked to join; the link goes on at once.
    await tester.tap(find.byKey(const ValueKey('approve-dee')));
    await tester.pumpAndSettle();
    expect(g.sent('answer_group_request'), [
      {'group': 'g-family', 'member': 'dee', 'approve': true}
    ]);
    await tester.scrollUntilVisible(find.byKey(const ValueKey('group-link-on')), 200, scrollable: find.byType(Scrollable).first);
    await tester.tap(find.byKey(const ValueKey('group-link-on')));
    await tester.pumpAndSettle();
    expect(g.sent('set_group_link'), [
      {'group': 'g-family', 'on': true}
    ]);

    // Who may add people: a choice, sent as core names it.
    await tester.scrollUntilVisible(find.byKey(const ValueKey('perm-row-add_members')), 200, scrollable: find.byType(Scrollable).first);
    await tester.tap(find.byKey(const ValueKey('perm-row-add_members')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('perm-members')));
    await tester.pumpAndSettle();
    expect(g.sent('set_group_permission'), [
      {'group': 'g-family', 'permission': 'add_members', 'who': 'members'}
    ]);

    // Leave asks.
    await tester.scrollUntilVisible(find.byKey(const ValueKey('group-leave')), 200, scrollable: find.byType(Scrollable).first);
    await tester.tap(find.byKey(const ValueKey('group-leave')));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('confirm-action')), findsOneWidget);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(g.sent('leave_plain_group'), isEmpty);
  });

  testWidgets('not an admin: people and permissions to read, nothing to press', (tester) async {
    tall(tester);
    final g = _Guild(family(admin: false));
    final store = _Store(g);
    await tester.pumpWidget(MaterialApp(home: GroupSettingsScreen(store: store, group: 'g-family')));
    await tester.pumpAndSettle();
    expect(tester.widget<ListTile>(find.byKey(const ValueKey('person-ada'))).onTap, isNull);
    expect(find.byKey(const ValueKey('group-add-people')), findsNothing);
    expect(find.byKey(const ValueKey('group-edit')), findsNothing);
    expect(find.byKey(const ValueKey('group-link-on')), findsNothing);
    await tester.scrollUntilVisible(find.byKey(const ValueKey('perm-row-add_members')), 200, scrollable: find.byType(Scrollable).first);
    expect(tester.widget<ListTile>(find.byKey(const ValueKey('perm-row-add_members'))).onTap, isNull);
  });

  testWidgets('Add people: contacts not in it, each added with core’s notice', (tester) async {
    tall(tester);
    final g = _Guild(family(admin: true));
    final store = _Store(g);
    await tester.pumpWidget(MaterialApp(home: AddPeopleScreen(store: store, group: 'g-family')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('add-grace')));
    await tester.pumpAndSettle();
    expect(g.sent('add_to_group'), [
      {
        'group': 'g-family',
        'members': ['grace']
      }
    ]);
    expect(find.text('Added'), findsOneWidget);
    expect(find.text('Added Grace to Family.'), findsOneWidget);
  });

  testWidgets('built-in commands: labelled in the popup; a question first, then run again confirmed', (tester) async {
    tall(tester);
    final g = _Guild(family(admin: true));
    final store = _Store(g);
    await tester.pumpWidget(MaterialApp(
      home: Scaffold(
        body: CommandSuggestions(store: store, typed: '/', onPick: (_) {}, commands: [
          {'name': 'shrug', 'description': 'Append ¯\\_(ツ)_/¯ to your message', 'usage': '[message]', 'builtin': true, 'bot_name': 'Built-in', 'kind': 'chat'},
        ]),
      ),
    ));
    expect(find.text('BUILT-IN'), findsOneWidget);
    expect(find.byType(BuiltinAvatar), findsOneWidget);

    g.command = (p) => p['confirmed'] == true ? {'kind': 'done', 'notice': 'Removed Ada from Family.'} : {'kind': 'confirm', 'confirm': confirm('Remove Ada', 'Remove')};
    var ran = false;
    await tester.pumpWidget(host((ctx) async => ran = await runSlash(ctx, store, 'g-family', '/kick Ada')));
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('confirm-action')), findsOneWidget);
    expect(g.sent('run_command').map((p) => p['confirmed']), [false]);
    await tester.tap(find.byKey(const ValueKey('confirm-action')));
    await tester.pumpAndSettle();
    expect(g.sent('run_command').map((p) => p['confirmed']), [false, true]);
    expect(ran, isTrue);
    expect(store.notice, 'Removed Ada from Family.');
  });

  testWidgets('a photo that couldn\'t be picked says why', (tester) async {
    tall(tester);
    const files = MethodChannel('signal_guilds/files');
    final messenger = tester.binding.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(files, (c) async => c.method == 'pick' ? throw PlatformException(code: 'pick_failed', message: 'No room for the copy') : null);
    addTearDown(() => messenger.setMockMethodCallHandler(files, null));
    final g = _Guild(family(admin: true));
    final store = _Store(g);
    await tester.pumpWidget(MaterialApp(home: GroupSettingsScreen(store: store, group: 'g-family')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('group-photo')));
    await tester.pumpAndSettle();
    expect(store.notice, 'No room for the copy');
    expect(g.sent('set_group_photo'), isEmpty);
  });
}
