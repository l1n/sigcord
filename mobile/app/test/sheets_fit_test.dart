// Every menu and small dialog on a small phone (320×568) and a common one
// (390×844), text plain and doubled: nothing overflows, and the last row or
// button is reached by scrolling and takes its tap. Each has the most it can
// hold: what an admin and Developer Mode add, a topic and a tag. A sheet
// that didn't scroll ended at 9/16 of the screen: under Photos, Files and
// Links, a channel's Delete Channel was cut off and took no taps. And no
// new one may come: lib's sheets and dialogs are read for a Column that
// nothing scrolls (row_sheet.dart's showRows is for menus). Drawn in Roboto,
// as the test font is twice as wide; fakes behind them.
import 'dart:async';
import 'dart:io';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/admin.dart';
import 'package:signal_guilds/appearance.dart' show showAppearanceSettings;
import 'package:signal_guilds/attachments.dart' show pickAttachments;
import 'package:signal_guilds/background.dart' show NativeBackground, showBackgroundSettings;
import 'package:signal_guilds/call_ui.dart' show StartCallSheet;
import 'package:signal_guilds/chat_media.dart' show ChatMediaScreen;
import 'package:signal_guilds/copy_ids.dart' show showCopySheet;
import 'package:signal_guilds/discover.dart' show DiscoverScreen;
import 'package:signal_guilds/dms.dart' show showChatMenu, showNewMessage;
import 'package:signal_guilds/emoji_info.dart' show showEmojiInfo;
import 'package:signal_guilds/events.dart' show EventsScreen, showEventForm;
import 'package:signal_guilds/forum.dart' show showNewPost;
import 'package:signal_guilds/messages.dart' show MessageTile;
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/notify_menu.dart' show showNotifyMenu;
import 'package:signal_guilds/plain_group.dart' show GroupSettingsScreen;
import 'package:signal_guilds/polls.dart' show showCreatePoll;
import 'package:signal_guilds/server_sheet.dart' show showServerActions;
import 'package:signal_guilds/store.dart';
import 'package:signal_guilds/stories/stories_screen.dart' show StoriesScreen;
import 'package:signal_guilds/theme.dart';
import 'package:signal_guilds/threads.dart' show ThreadScreen, startThread;
import 'package:signal_guilds/webhook_avatar.dart' show showWebhookCard;

const _at = 1765800000000;
const _long = 'Do you want to take everyone who follows this out of it, on every device they have, and delete what it holds? This can’t be undone, by you or by anyone else here.';

Json _ask(String title) => {'title': title, 'body': _long, 'action': title, 'danger': true};

/// Core, as far as the sheets ask it, with Developer Mode on.
class _Guild extends Fake implements Guild {
  static var _made = 0;

  /// Its listings' own links: Discover keeps a link's preview.
  final nth = _made++;

  @override
  Stream<Map<String, dynamic>> get changes => const Stream.empty();

  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async => switch (method) {
        'copy_items' => [
            for (final l in ['Copy Channel ID', 'Copy Signal Group ID', 'Copy Server ID']) {'key': l, 'label': l, 'text': l, 'id': true}
          ],
        'notify_setting' => {'level': 'default', 'muted': true, 'forever': true},
        'member_actions' => {
            'rows': [
              {'key': 'introduce', 'label': 'Introduce to Someone'},
              {'key': 'invite', 'label': 'Invite to Server'},
              {'key': 'buzz', 'label': 'Buzz'},
              {'key': 'share_location', 'label': 'Share Location'},
              {'key': 'nickname', 'label': 'Change Nickname', 'first': true},
              {'key': 'timeout', 'label': 'Time Out Ada'},
              {'key': 'kick', 'label': 'Kick Ada', 'danger': true},
              {'key': 'ban', 'label': 'Ban Ada', 'danger': true},
            ],
            'roles': [
              for (final r in ['Admin', 'Moderator', 'Night Shift', 'Owl Watch', 'Bookworm']) {'id': r, 'name': r, 'has': true, 'toggle': true}
            ],
          },
        'chat_media' => {
            'items': [
              if (params['tab'] == 'links')
              {
                'group': 'g',
                'author': 'ada',
                'author_name': 'Ada',
                'sent_at': _at,
                'place': 0,
                'can_forward': true,
                'link': {'url': 'https://example.org/owls', 'title': 'Owls', 'host': 'example.org'},
              }
            ],
            'next': null,
          },
        'group_settings' || 'plain_group' => _family,
        'stories' => {
            'on': true,
            'mine': <Json>[],
            'rows': [
              {
                'chat': 'ada',
                'name': 'Ada',
                'hidden': false,
                'unviewed': false,
                'items': <Json>[],
              }
            ],
            'hidden': <Json>[],
            'unviewed': 0,
          },
        'threads' || 'thread_messages' => <Json>[],
        'new_message_people' => [
            {'aci': 'ada', 'name': 'Ada'}
          ],
        'invite_candidates' => [
            for (var i = 0; i < 12; i++) {'aci': 'friend$i', 'name': 'Friend $i', 'label': 'Friend $i', 'number': '+1 555 010 00$i'}
          ],
        'server_settings' => {'vanity': null},
        'role_editor' => {
            'permissions': [
              for (final l in ['Send Messages', 'Mention @everyone, @here and All Roles', 'Administrator']) {'key': l, 'label': l, 'on': l.startsWith('Mention'), 'can_change': true}
            ],
            'start': {'color': 0x5865F2, 'hoist': true},
            'colors': [0x5865F2],
          },
        'discover' => [
            for (final n in ['Night Owls', 'Bookworms of the Long Winter Evenings'])
              {'url': 'https://signal.group/#$n$nth', 'name': n, 'description': _long, 'tags': ['sky', 'books'], 'directory': 'Town Square', 'channel': 'server-directory', 'vanity': null}
          ],
        // One that's asked already, one to ask.
        'preview_invite' => {'title': 'x', 'member_count': 12, 'server': true, 'approval': true, 'joined': false, 'requested': '${params['url']}'.contains('Bookworms')},
        _ => null,
      };

  @override
  Future<dynamic> callApart(String method, [Map<String, dynamic> params = const {}]) => call(method, params);
}

final _family = {
  'group': 'g-family',
  'title': 'Family',
  'description': 'Sunday dinners',
  'photo': '',
  'member_line': '2 members',
  'powers': {'admin': true, 'edit_details': true, 'add': true},
  'members': [
    {'aci': 'me', 'name': 'You', 'admin': true, 'me': true, 'can_remove': false, 'can_make_admin': false, 'can_remove_admin': false},
    {'aci': 'ada', 'name': 'Ada', 'admin': true, 'me': false, 'can_remove': true, 'can_make_admin': true, 'can_remove_admin': true, 'remove': _ask('Remove Ada')},
  ],
  'invited': <dynamic>[],
  'requesting': <dynamic>[],
  'link': {'on': true, 'approval': false, 'url': 'https://signal.group/#x', 'can_change': true, 'line': 'On', 'reset': _ask('Reset')},
  'permissions': [
    {
      'key': 'send_messages',
      'title': 'Send messages',
      'description': _long,
      'value': 'admins',
      'label': 'Only admins',
      'can_change': true,
      'choices': [
        {'value': 'members', 'label': 'All members', 'on': false},
        {'value': 'admins', 'label': 'Only admins', 'on': true},
      ],
    }
  ],
  'leave': _ask('Leave group'),
  'leave_first': '',
};

class _Store extends GuildStore {
  _Store() : super(_Guild()) {
    me = 'me';
    serverId = 'srv';
    channel = {'group': 'g', 'id': 'c1', 'name': 'announcements', 'kind': 'announcement', 'can_send': true};
    tree = {
      'name': 'Night Owls',
      'can': {'manage_channels': true, 'manage_roles': true, 'manage_events': true, 'create_invite': true, 'invite': true, 'manage_server': true},
      'caps': {'settings': true, 'overview': true, 'group_admin': true, 'invites': true, 'join_requests': true},
      'can_mark_read': true,
      'invite_link': 'https://example.org/i',
      'invites': 'approval',
      'join_requests': 2,
      'invite_codes': [
        {'code': 'owlnight', 'by_name': 'Ada', 'live': true, 'mine': true, 'url': 'https://example.org/i#owlnight', 'status': null}
      ],
      'can_leave': true,
      'categories': [
        {
          'id': 'cat',
          'name': 'Text',
          'channels': [
            {'group': 'g', 'id': 'c1', 'name': 'announcements', 'kind': 'announcement', 'tags': ['sightings', 'sky']}
          ],
        }
      ],
    };
    followTargets = [
      {'server': 'b', 'name': 'Book people'}
    ];
    events = [
      {'id': 'e', 'name': 'Watch party', 'status': 'scheduled', 'start': _at, 'location': 'Park', 'can_manage': true}
    ];
  }
  @override
  Future<Uint8List?> avatarOf(String aci) async => null;
}

const _channel = {
  'id': 'c1',
  'group': 'g',
  'name': 'announcements',
  'kind': 'announcement',
  'joined': true,
  'locked': true,
  'opt_in': true,
  'following': true,
  'topic': 'Server news. Only admins post here, and everyone may react.',
  'can_mark_unread': true,
  'timer_note': 'Messages disappear after 4 weeks. An admin of its Signal group can change it.',
};

const _dm = {
  'group': 'g-ada',
  'kind': 'dm',
  'peer': 'ada',
  'name': 'Ada',
  'can_mark_unread': true,
  'timer_note': 'Messages disappear after 4 weeks.',
  'has_safety_number': true,
  'can_block': true,
  'can_report_spam': true,
  'can_delete_chat': true,
};

final _thread = {'id': 't1', 'name': 'Owls', 'group': 'g', 'root_author': 'ada', 'root_sent_at': _at, 'archived': false, 'can_manage': true, 'server': 'srv'};

final _message = {
  'group': 'g',
  'author': 'ada',
  'author_name': 'Ada',
  'author_color': null,
  'sent_at': _at,
  'body': 'hello there',
  'spans': [
    {'segment': {'t': 'text', 'text': 'hello there'}}
  ],
  'reactions': <Json>[],
  'can_forward': true,
  'actions': {
    for (final k in ['can_react', 'can_reply', 'can_edit', 'can_pin', 'can_delete', 'can_delete_for_all', 'can_thread', 'can_report', 'can_mark_unread', 'can_forward']) k: true
  },
};

typedef _Open = Future<void> Function(WidgetTester t, _Store store);

Widget _app(Widget home) => MaterialApp(theme: buildTheme(), home: home);

/// Opened from a page's button.
_Open _by(void Function(BuildContext ctx, _Store store) open) => (t, store) async {
      await t.pumpWidget(_app(Scaffold(body: Builder(builder: (ctx) => Center(child: TextButton(onPressed: () => open(ctx, store), child: const Text('open')))))));
      await t.tap(find.text('open'));
    };

/// On [screen], by a tap (or a long press) on [at].
_Open _on(Widget Function(_Store store) screen, Finder at, {bool long = false}) => (t, store) async {
      await t.pumpWidget(_app(screen(store)));
      await t.pumpAndSettle();
      if (!at.evaluate().isNotEmpty) await t.scrollUntilVisible(at, 200, scrollable: find.byType(Scrollable).first);
      await t.ensureVisible(at.first);
      await t.pumpAndSettle();
      await (long ? t.longPress(at.first) : t.tap(at.first));
    };

final _menus = <String, _Open>{
  'a channel’s': _by((ctx, s) => showChannelSheet(ctx, s, _channel)),
  'a category’s': _by((ctx, s) => showCategorySheet(ctx, s, {'id': 'cat', 'name': 'Text', 'channels': <dynamic>[]})),
  'a 1:1 chat’s': _by((ctx, s) => showChatMenu(ctx, s, _dm)),
  'a plain group’s': _by((ctx, s) => showChatMenu(ctx, s, {..._dm, 'kind': 'group', 'peer': null, 'group': 'g-family', 'name': 'Family'})),
  'a server’s on the rail': _by((ctx, s) => showServerActions(ctx, s, {'id': 'srv', 'name': 'Night Owls'})),
  'a server’s': _by(showServerMenu),
  'mute and notifications': _by((ctx, s) => showNotifyMenu(ctx, s, target: 'g', place: {'kind': 'text', 'name': 'general', 'in_category': true})),
  'only ids to copy': _by((ctx, s) => showCopySheet(ctx, s, {'kind': 'category'}, heading: 'TEXT CHANNELS')),
  'an emoji’s': _by((ctx, s) => showEmojiInfo(ctx, s, {'t': 'custom', 'name': 'owl_eyes', 'pack_id': 'p', 'pack_key': 'k', 'sticker_id': 1, 'fallback': '🦉'})),
  'attaching': _by((ctx, s) => pickAttachments(ctx, waiting: [], now: true, poll: () async {}, contact: () async {}, failed: (_) {})),
  'attaching, in a thread': _by((ctx, s) => pickAttachments(ctx, waiting: [], thread: true, now: true, contact: () async {}, failed: (_) {})),
  'a thread’s': _on((s) => ThreadScreen(store: s, thread: _thread), find.byIcon(Icons.more_vert)),
  'an event’s': _on((s) => EventsScreen(store: s), find.byIcon(Icons.more_horiz)),
  'a link’s in Photos, Files and Links': (t, s) async {
    await t.pumpWidget(_app(ChatMediaScreen(store: s, group: 'g', name: 'general')));
    await t.pumpAndSettle();
    await t.ensureVisible(find.text('Links'));
    await t.tap(find.text('Links'));
    await t.pumpAndSettle();
    await t.tap(find.byTooltip('More').first);
  },
  'a group permission’s': _on((s) => GroupSettingsScreen(store: s, group: 'g-family'), find.text('Send messages')),
  'a group member’s': _on((s) => GroupSettingsScreen(store: s, group: 'g-family'), find.text('Ada')),
  'a story’s': _on((s) => StoriesScreen(store: s), find.byKey(const ValueKey('story-row-ada')), long: true),
};

/// As tall as the screen under the clock, if need be.
final _tall = <String, _Open>{
  'a message’s': _on((s) => Scaffold(body: ListView(children: [MessageTile(store: s, msg: _message, grouped: false)])), find.byType(MessageTile), long: true),
  'a member’s': _by((ctx, s) => showMemberSheet(ctx, s, {'aci': 'ada', 'name': 'Ada', 'presence': 'online', 'client_line': 'On sigcord'})),
};

final _dialogs = <String, _Open>{
  'a question': _by((ctx, s) => confirm(ctx, 'Delete “the-longest-channel-name-there-is”?', _long, 'Delete Channel')),
  'a new server': _by(showCreateServer),
  'a new thread': _by((ctx, s) => startThread(ctx, s, {'group': 'g', 'author': 'ada', 'sent_at': _at, 'body': 'who has chapter 3?'})),
};

final _others = <String, _Open>{
  'messages while closed': _by((ctx, s) => showBackgroundSettings(ctx)),
  'a new message': _by(showNewMessage),
  'a new event': _by(showEventForm),
  'a new poll': _by(showCreatePoll),
  'a new post': _by(showNewPost),
  'themes': _by((ctx, s) => showAppearanceSettings(ctx)),
  'a webhook author’s card': _by((ctx, s) => showWebhookCard(ctx, s,
      {'group': 'g', 'author': 'ada', 'author_name': 'Ada', 'webhook': 'Dee', 'bridged_from': 'Discord'}, onViewHost: (_) {})),
  'bans': _by(showBans),
  'emoji and sticker packs': _by(showEmojiManager),
  'a group’s call': _by((ctx, s) => showModalBottomSheet<void>(
      context: ctx, isScrollControlled: true, builder: (_) => StartCallSheet(store: s, title: 'Family', members: const ['me', 'ada', 'linus']))),
};

void main() {
  WidgetController.hitTestWarningShouldBeFatal = true;
  final messenger = TestWidgetsFlutterBinding.ensureInitialized().defaultBinaryMessenger;

  setUpAll(() async {
    final fonts = '${Platform.environment['FLUTTER_ROOT']}/bin/cache/artifacts/material_fonts';
    await (FontLoader('Roboto')..addFont(Future.value(ByteData.sublistView(File('$fonts/Roboto-Regular.ttf').readAsBytesSync())))).load();
  });
  setUp(() {
    messenger.setMockMethodCallHandler(SystemChannels.platform, (_) async => null);
    messenger.setMockMethodCallHandler(NativeBackground.ch, (_) async => {'stay': true, 'battery_exempt': false, 'full_screen': false});
  });
  tearDown(() {
    messenger.setMockMethodCallHandler(SystemChannels.platform, null);
    messenger.setMockMethodCallHandler(NativeBackground.ch, null);
  });

  /// Each, on each phone at each text size: opened, and [then].
  void each(Map<String, _Open> all, Future<void> Function(WidgetTester t, double high) then) {
    for (final MapEntry(key: name, value: open) in all.entries) {
      for (final (size, top, bottom) in const [(Size(320, 568), 20.0, 0.0), (Size(390, 844), 47.0, 34.0)]) {
        for (final scale in const [1.0, 2.0]) {
          testWidgets('$name, ${size.width.round()}×${size.height.round()}, text at $scale', (t) async {
            t.view.devicePixelRatio = 2;
            t.view.physicalSize = size * 2;
            t.view.padding = t.view.viewPadding = FakeViewPadding(top: top * 2, bottom: bottom * 2);
            t.platformDispatcher.textScaleFactorTestValue = scale;
            addTearDown(t.view.reset);
            addTearDown(t.platformDispatcher.clearAllTestValues);
            await open(t, _Store());
            await t.pumpAndSettle();
            await then(t, size.height);
            await t.pumpWidget(const SizedBox());
            await t.pumpAndSettle(const Duration(seconds: 5));
          });
        }
      }
    }
  }

  /// Scrolled to and tapped, [last] does what closes what it's in.
  Future<void> reach(WidgetTester t, Finder last) async {
    expect(last, findsOneWidget);
    final it = last.evaluate().single;
    await t.ensureVisible(last);
    await t.pumpAndSettle();
    await t.tap(last);
    await t.pumpAndSettle();
    expect(it.mounted, isFalse, reason: 'its tap closes it');
  }

  group('a menu', () {
    each(_menus, (t, high) async {
      final sheet = find.byType(BottomSheet);
      expect(t.getTopLeft(sheet).dy, greaterThanOrEqualTo(high * 0.1), reason: 'some of the screen above it, to tap it away');
      await reach(t, find.descendant(of: sheet, matching: find.byType(ListTile)).last);
    });
    each(_tall, (t, _) => reach(t, find.descendant(of: find.byType(BottomSheet), matching: find.byType(ListTile)).last));
  });

  group('a dialog', () {
    each(_dialogs, (t, _) => reach(t, find.descendant(of: find.byType(Dialog), matching: find.bySubtype<ButtonStyleButton>()).last));
  });

  group('a sheet', () {
    each(_others, (t, _) async {
      final last = find.descendant(of: find.byType(BottomSheet), matching: find.byType(Text)).last;
      await t.ensureVisible(last);
      await t.pumpAndSettle();
      expect(last.hitTestable(), findsOneWidget);
      expect(t.getTopLeft(find.byType(BottomSheet)).dy, greaterThanOrEqualTo(t.view.padding.top / 2), reason: 'under the clock');
    });
  });

  // The link, its limits and the codes, and under them the people, whose
  // rows are made as they're scrolled to.
  each({'inviting people': _by((ctx, s) => showInvite(ctx, s))}, (t, _) async {
    for (final at in [find.text('Join Requests'), find.textContaining('owlnight'), find.text('Friend 11')]) {
      await t.scrollUntilVisible(at, 150, scrollable: find.descendant(of: find.byType(BottomSheet), matching: find.byType(Scrollable)).first);
      await t.pumpAndSettle();
      expect(at.hitTestable(), findsOneWidget);
    }
  });

  testWidgets('typing in the invite sheet: the vanity name’s box stays, and a name’s puts the link away', (t) async {
    t.view.devicePixelRatio = 2;
    t.view.physicalSize = const Size(390, 844) * 2;
    addTearDown(t.view.reset);
    await _by((ctx, s) => showInvite(ctx, s))(t, _Store());
    await t.pumpAndSettle();
    final sheet = find.descendant(of: find.byType(BottomSheet), matching: find.byType(Scrollable)).first;
    final boxes = find.descendant(of: find.byType(BottomSheet), matching: find.byType(TextField));
    for (final (box, link) in [(boxes.first, findsOneWidget), (boxes.last, findsNothing)]) {
      await t.scrollUntilVisible(box, 150, scrollable: sheet);
      await t.pumpAndSettle();
      await t.tap(box);
      t.view.viewInsets = FakeViewPadding(bottom: 300 * 2);
      await t.pumpAndSettle();
      expect(find.text('Join Requests'), link);
      await t.enterText(box, 'x');
      await t.pumpAndSettle();
      expect(find.text('x'), findsOneWidget);
    }
    await t.pumpWidget(const SizedBox());
    await t.pumpAndSettle(const Duration(seconds: 5));
  });

  // Its button ("Ask to Join"), or that we've asked, beside a server's name
  // where there's room for both, and under it where there isn't.
  for (final (width, scale, beside) in const [(390.0, 1.0, true), (320.0, 2.0, false)]) {
    testWidgets('a listing’s button, ${width.round()} wide, text at $scale', (t) async {
      t.view.devicePixelRatio = 2;
      t.view.physicalSize = Size(width, 1600) * 2;
      t.platformDispatcher.textScaleFactorTestValue = scale;
      addTearDown(t.view.reset);
      addTearDown(t.platformDispatcher.clearAllTestValues);
      await t.pumpWidget(_app(DiscoverScreen(store: _Store())));
      await t.pumpAndSettle();
      final name = t.getRect(find.text('Night Owls'));
      final ask = t.getRect(find.widgetWithText(FilledButton, 'Ask to Join'));
      expect(find.text('Asked'), findsOneWidget, reason: 'the other one waits for its admins');
      expect(ask.top < name.bottom, beside, reason: '$ask beside $name');
      expect(name.width, greaterThan(60 * scale), reason: 'the name keeps its room');
    });
  }

  // What shows whole, where it used to fade, be clipped or end in "…".
  for (final (what, width, scale, open, words, lines) in <(String, double, double, _Open, String, int)>[
    ('the longest permission in the role editor', 320, 1.5, _by((ctx, s) => showRoleEditor(ctx, s)), 'Mention @everyone, @here and All Roles', 4),
    ('the invite link’s limit', 320, 2.0, _by((ctx, s) => showInvite(ctx, s)), 'No limit', 1),
    ('what the server’s icon is', 390, 1.0, _by(showServerSettings), "One emoji. Leave it empty to show the server's initials.", 2),
  ]) {
    testWidgets('$what shows whole, ${width.round()} wide, text at $scale', (t) async {
      t.view.devicePixelRatio = 2;
      t.view.physicalSize = Size(width, 1600) * 2;
      t.platformDispatcher.textScaleFactorTestValue = scale;
      addTearDown(t.view.reset);
      addTearDown(t.platformDispatcher.clearAllTestValues);
      await open(t, _Store());
      await t.pumpAndSettle();
      final label = find.text(words, skipOffstage: false).first;
      final text = t.renderObject<RenderParagraph>(find.descendant(of: label, matching: find.byType(RichText, skipOffstage: false), skipOffstage: false));
      final line = text.getFullHeightForCaret(const TextPosition(offset: 0));
      final needs = text.getMaxIntrinsicHeight(text.constraints.maxWidth);
      expect(text.didExceedMaxLines, isFalse);
      expect((needs / line).round(), lines, reason: '${text.size}, a line $line high');
      expect(text.size.height, greaterThanOrEqualTo(needs - 0.5), reason: 'room for all of it');
      await t.pumpWidget(const SizedBox());
      await t.pumpAndSettle(const Duration(seconds: 5));
    });
  }

  for (final scale in const [1.0, 2.0]) {
    Future<void> small(WidgetTester t, _Open open) async {
      t.view.devicePixelRatio = 2;
      t.view.physicalSize = const Size(320, 568) * 2;
      t.platformDispatcher.textScaleFactorTestValue = scale;
      addTearDown(t.view.reset);
      addTearDown(t.platformDispatcher.clearAllTestValues);
      await open(t, _Store());
      await t.pumpAndSettle();
    }

    // It stands on the box's upper edge, where the scrolling began.
    for (final (form, label, open) in <(String, String, _Open)>[
      ('a channel’s', 'Channel name', _by((ctx, s) => showChannelEditor(ctx, s))),
      ('a role’s', 'Role name', _by((ctx, s) => showRoleEditor(ctx, s))),
      ('the server’s', 'Server name', _by(showServerSettings)),
    ]) {
      testWidgets('$form first label isn’t cut above, text at $scale', (t) async {
        await small(t, open);
        await t.enterText(find.byType(TextField).first, 'owls');
        await t.pumpAndSettle();
        final scroll = find.descendant(of: find.byType(AlertDialog), matching: find.byType(SingleChildScrollView)).first;
        Scrollable.of(t.element(find.byType(TextField).first)).position.jumpTo(0);
        await t.pumpAndSettle();
        expect(t.getRect(find.text(label)).top, greaterThanOrEqualTo(t.getRect(scroll).top));
      });
    }

    for (final (title, open) in <(String, _Open)>[('Roles', _by(showRoles)), ('Emoji — 0', _by(showEmojiManager))]) {
      testWidgets('“$title” isn’t broken by the button beside it, text at $scale', (t) async {
        await small(t, open);
        final text = t.renderObject<RenderParagraph>(find.descendant(of: find.text(title), matching: find.byType(RichText)));
        expect(text.getMaxIntrinsicHeight(text.constraints.maxWidth), lessThan(1.5 * text.getFullHeightForCaret(const TextPosition(offset: 0))));
      });
    }
  }

  test('no sheet or dialog in lib holds a Column that nothing scrolls', () {
    final bad = <String>[];
    for (final f in Directory('lib').listSync(recursive: true).whereType<File>().where((f) => f.path.endsWith('.dart'))) {
      final s = f.readAsStringSync();
      for (final m in RegExp(r'\b(showModalBottomSheet|showDialog)\b(<[^(]*>)?\(').allMatches(s)) {
        final c = _callAt(s, m.end - 1);
        final holds = RegExp(r'\b(Column|AlertDialog)\(').hasMatch(c);
        final scrolls = RegExp(r'scrollable: true|\b(SingleChildScrollView|ListView|GridView|CustomScrollView|SavedDialog)\b').hasMatch(c);
        if (holds && !scrolls) bad.add('${f.path}:${'\n'.allMatches(s.substring(0, m.start)).length + 1}');
      }
    }
    expect(bad, isEmpty, reason: 'a menu opens with showRows (row_sheet.dart); a dialog is scrollable: true');
  });
}

/// The call whose "(" is at [i], strings and comments passed over.
String _callAt(String s, int i) {
  var depth = 0;
  String? quote;
  for (var j = i; j < s.length; j++) {
    final c = s[j];
    if (quote != null) {
      if (c == r'\') {
        j++;
      } else if (c == quote) {
        quote = null;
      }
    } else if (c == "'" || c == '"') {
      quote = c;
    } else if (s.startsWith('//', j)) {
      j = s.indexOf('\n', j);
    } else if ('([{'.contains(c)) {
      depth++;
    } else if (')]}'.contains(c) && --depth == 0) {
      return s.substring(i, j + 1);
    }
  }
  return s.substring(i);
}
