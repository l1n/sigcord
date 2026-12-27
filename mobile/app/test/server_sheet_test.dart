// Discord's long-press on a server in the rail (server_sheet.dart): what it
// offers follows our permissions in that server, each item reaches the
// store's existing action for that server (not the open one), and Leave
// asks first. The native library isn't loaded under `flutter test`, so the
// store is a fake that logs what it's asked.
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/pure.dart';
import 'package:signal_guilds/server_sheet.dart';
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/theme.dart';

class _Store extends Fake implements GuildStore {
  final log = <String>[];

  /// The server open in the app, and what `channels` gives for each.
  @override
  String? serverId = 'open';
  final trees = <String, Json>{};
  @override
  Json? get tree => trees[serverId];
  @override
  Future<Json?> serverTree(String id) async {
    log.add('tree $id');
    return trees[id];
  }

  @override
  List<Json>? segmentsOf(String text) => null;
  @override
  Future<void> markServerRead(String server) async => log.add('read $server');
  @override
  List<Json> get rail => const [];
  /// Muted (for good, at Only @mentions), or nothing set.
  bool muted = false;
  @override
  Future<Json> notifySetting(String target) async => muted ? {'muted': true, 'forever': true, 'level': 'mentions'} : {'level': 'default'};
  @override
  Future<void> setNotify(String target, {required String level, int? mutedUntil, bool forever = false}) async =>
      log.add('notify $target $level${mutedUntil != null || forever ? ' muted' : ''}');
  @override
  Future<void> leaveServer([String? id]) async => log.add('leave $id');
  @override
  void showNotice(String text) => log.add('notice $text');
}

Json _server(String id, {int unread = 0, int mentions = 0, bool muted = false}) =>
    {'id': id, 'name': 'Night Owls', 'unread': unread, 'mentions': mentions, 'muted': muted};

/// A tree as core gives it: what we may do (`can`) and the settings pages
/// we'd see (`caps`), worked out from our roles there; the link only for
/// those who may invite, and Leave for a server we don't own.
Json _tree({bool owner = false, List<String> can = const [], List<String> caps = const [], String? link, bool markRead = false}) => {
      'name': 'Night Owls',
      'is_owner': owner,
      'can': {for (final c in can) c: true},
      'caps': {for (final c in caps) c: true},
      if (link != null && can.contains('invite')) 'invite_link': link,
      'can_mark_read': markRead,
      'can_leave': !owner,
    };

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  test('what it offers follows what core says we may do there', () {
    const link = 'https://signal.group/#abc';
    final member = ServerSheetInfo.of(_server('s', unread: 3), _tree(link: link, markRead: true));
    expect((member.markRead, member.settings, member.invite, member.leave), (true, false, null, true));
    // Server settings by core's caps.settings (some page of it is ours,
    // the Invites page here), as on the computer: not the overview alone.
    final inviter = ServerSheetInfo.of(_server('s'), _tree(can: ['invite'], caps: ['invites', 'settings'], link: link));
    expect((inviter.markRead, inviter.settings, inviter.invite), (false, true, link));
    expect(ServerSheetInfo.of(_server('s'), _tree(caps: ['overview'])).settings, isFalse, reason: 'core’s answer, not a page of ours');
    expect(ServerSheetInfo.of(_server('s'), _tree(can: ['invite'])).invite, isNull, reason: 'no link turned on');
    final admin = ServerSheetInfo.of(_server('s', mentions: 1), _tree(can: ['invite', 'manage_server', 'administrator'], caps: ['overview', 'invites', 'settings'], link: link, markRead: true));
    expect((admin.markRead, admin.settings, admin.invite, admin.leave), (true, true, link, true));
    // Mark as read goes by the tree's can_mark_read, not the rail's
    // counts: a muted channel's unread isn't on the rail, but reading the
    // server reads it.
    expect(ServerSheetInfo.of(_server('s'), _tree(markRead: true)).markRead, isTrue, reason: 'only muted channels unread');
    expect(ServerSheetInfo.of(_server('s', unread: 2), _tree()).markRead, isFalse, reason: 'core says there’s nothing to read');
    expect(ServerSheetInfo.of(_server('s', unread: 2), null).markRead, isFalse, reason: 'its tree couldn’t be read');
    final owner = ServerSheetInfo.of(_server('s', muted: true), _tree(owner: true, can: ['invite', 'manage_server'], caps: ['overview', 'settings'], link: link));
    expect((owner.settings, owner.invite, owner.leave), (true, link, false), reason: 'the owner hands it on first');
    final unknown = ServerSheetInfo.of(_server('s'), null);
    expect((unknown.settings, unknown.invite, unknown.leave), (false, null, false), reason: 'its tree couldn’t be read');
  });

  group('the sheet', () {
    late _Store store;
    late List<String?> copied;
    setUp(() {
      store = _Store();
      copied = [];
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
        if (call.method == 'Clipboard.setData') copied.add((call.arguments as Map)['text'] as String?);
        return null;
      });
    });
    tearDown(
        () => TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger.setMockMethodCallHandler(SystemChannels.platform, null));

    /// A rail icon for [server] (under its name's tooltip, as the rail's
    /// is), long-pressed.
    Future<void> longPress(WidgetTester tester, Json server) async {
      await tester.pumpWidget(MaterialApp(
        theme: buildTheme(),
        home: Scaffold(
          body: Builder(
            builder: (context) => Center(
              child: Tooltip(
                message: server['name'] as String,
                child: InkWell(
                  onTap: () => store.log.add('open ${server['id']}'),
                  onLongPress: () => showServerActions(context, store, server),
                  child: const SizedBox(width: 48, height: 48, child: Text('NO')),
                ),
              ),
            ),
          ),
        ),
      ));
      await tester.longPress(find.text('NO'));
      await tester.pumpAndSettle();
    }

    testWidgets('a member’s: mark read, mute, leave; for that server, not the open one', (tester) async {
      store.trees['other'] = _tree(markRead: true);
      await longPress(tester, _server('other', unread: 2));
      expect(store.log, ['tree other'], reason: 'read without opening it');
      expect(find.text('Night Owls'), findsOneWidget, reason: 'the sheet’s title, not the tooltip too');
      expect(find.text('Mark As Read'), findsOneWidget);
      // Core's mute and notification rows, as the server menu's.
      expect(find.text('Mute Server'), findsOneWidget);
      expect(find.text('Notification Settings'), findsOneWidget);
      expect(find.text('Leave Server'), findsOneWidget);
      expect(find.text('Server Settings'), findsNothing);
      expect(find.text('Copy Invite Link'), findsNothing);

      await tester.tap(find.text('Mark As Read'));
      await tester.pumpAndSettle();
      expect(store.log.last, 'read other');
      expect(find.text('Mute Server'), findsNothing, reason: 'the sheet went');
    });

    testWidgets('leaving asks first, with the server menu’s question from core, red', (tester) async {
      store.trees['other'] = _tree();
      await longPress(tester, _server('other'));
      await tester.tap(find.text('Leave Server'));
      await tester.pumpAndSettle();
      final ask = Pure.leaveServerConfirm('Night Owls');
      expect(ask['title'], 'Leave \'Night Owls\'');
      expect(find.text(ask['title'] as String), findsOneWidget);
      expect(find.text(ask['body'] as String), findsOneWidget);
      final button = find.byKey(const ValueKey('confirm-action'));
      expect(find.descendant(of: button, matching: find.text('Leave Server')), findsOneWidget);
      expect(tester.widget<FilledButton>(button).style?.backgroundColor?.resolve({}), Palette.dangerFill);
      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();
      expect(store.log.where((l) => l.startsWith('leave')), isEmpty);

      await tester.longPress(find.text('NO'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Leave Server'));
      await tester.pumpAndSettle();
      await tester.tap(button);
      await tester.pumpAndSettle();
      expect(store.log.last, 'leave other');
    });

    testWidgets('an admin’s: settings and the invite link; muted, it unmutes; nothing unread, Mark as read rests', (tester) async {
      const link = 'https://signal.group/#abc';
      store.trees['open'] = _tree(can: ['manage_server', 'invite'], caps: ['overview', 'invites', 'settings'], link: link);
      store.muted = true;
      await longPress(tester, _server('open', muted: true));
      expect(find.text('Muted until you turn it back on'), findsOneWidget, reason: 'under core’s Unmute Server');
      expect(store.log.where((l) => l.startsWith('tree')), isEmpty, reason: 'the open server’s tree is at hand');
      expect(find.text('Server Settings'), findsOneWidget);
      expect(find.text('Copy Invite Link'), findsOneWidget);
      expect(tester.widget<ListTile>(find.byKey(const ValueKey('server-mark-read'))).enabled, isFalse);

      await tester.tap(find.text('Copy Invite Link'));
      await tester.pumpAndSettle();
      expect(copied, [link]);
      expect(store.log.last, 'notice Invite link copied.');

      await tester.longPress(find.text('NO'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Unmute Server'));
      await tester.pumpAndSettle();
      expect(store.log.last, 'notify open mentions', reason: 'unmuted, its level kept');
    });

    testWidgets('the owner can’t leave from here, and Home has no sheet', (tester) async {
      store.trees['open'] = _tree(owner: true, can: ['manage_server'], caps: ['overview', 'settings']);
      await longPress(tester, _server('open'));
      expect(find.text('Server Settings'), findsOneWidget);
      expect(find.text('Leave Server'), findsNothing);
      await tester.tapAt(const Offset(10, 10));
      await tester.pumpAndSettle();

      await longPress(tester, {'id': 'home', 'name': 'Home'});
      expect(find.text('Mark As Read'), findsNothing);
      expect(store.log, isNot(contains('open home')), reason: 'a long press isn’t a tap');
    });
  });
}
