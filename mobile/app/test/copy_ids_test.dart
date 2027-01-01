// Developer Mode on the phone (copy_ids.dart; see DESIGN.md, Developer
// Mode): Settings' switch keeps it in core, a message's long-press sheet
// draws core's Copy Text where its other copy was and the ids at its foot,
// a channel's sheet ends with its ids, and a long-press on something with
// no sheet of its own opens one only when there's something to copy. Each
// item puts its text on the clipboard and closes the sheet. What the items
// are is core's (engine/copy_ids.rs, tested there): here a fake answers
// copy_items as core would.
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/admin.dart' show showChannelSheet;
import 'package:signal_guilds/copy_ids.dart';
import 'package:signal_guilds/emoji_use.dart';
import 'package:signal_guilds/messages.dart' show MessageTile;
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/store.dart';
import 'package:signal_guilds/theme.dart';

Json _item(String label, String text, {bool id = true}) => {'key': label, 'label': label, 'text': text, 'id': id};

/// Core, as far as these sheets ask it: Developer Mode, and what to copy.
class _Guild extends Fake implements Guild {
  final calls = <(String, Map<String, dynamic>)>[];
  bool developer = false;

  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    calls.add((method, params));
    switch (method) {
      case 'developer_mode':
        return developer;
      case 'set_developer_mode':
        developer = params['on'] as bool;
        return null;
      case 'copy_items':
        final t = params['target'] as Map;
        final ids = switch (t['kind']) {
          'message' => [_item('Copy Message Timestamp', '${t['sent_at']}'), _item('Copy Author ID', t['author'] as String)],
          'channel' => [_item('Copy Channel ID', 'general'), _item('Copy Signal Group ID', t['group'] as String)],
          'category' => [_item('Copy Category ID', t['category'] as String)],
          _ => <Json>[],
        };
        return [
          if (t['kind'] == 'message') _item('Copy Text', 'hello there', id: false),
          if (developer) ...ids,
        ];
    }
    return null;
  }

  List<Map<String, dynamic>> targets() => [for (final c in calls) if (c.$1 == 'copy_items') (c.$2['target'] as Map).cast<String, dynamic>()];
}

/// What a message tile and a channel's sheet read.
class _Store extends Fake implements GuildStore {
  _Store(this.guild);
  @override
  final _Guild guild;
  @override
  Json? channel = {'group': 'g', 'kind': 'dm', 'can_react': true, 'can_send': false};
  @override
  int? actionsFor;
  @override
  List<Json> emoji = [];
  @override
  bool get isHome => true;
  @override
  String? serverId = 'srv';
  @override
  Json? tree;
  @override
  DateTime? get timedOutUntil => null;
  @override
  List<Json> get memberList => const [];
  @override
  List<Json> get followTargets => const [];
  @override
  List<Json> attachmentsOf(Json msg) => const [];
  @override
  List<Json>? segmentsOf(String text) => null;
  @override
  Future<Uint8List?> avatarOf(String aci) async => null;
  @override
  bool can(String p) => false;
}

// Just now: another year's date doesn't fit in the tests' wide letters.
final _sentAt = DateTime.now().millisecondsSinceEpoch - 60000;

Json _msg() => {
      'group': 'g',
      'author': 'ada',
      'author_name': 'Ada',
      'author_color': null,
      'sent_at': _sentAt,
      'body': 'hello there',
      'spans': [
        {
          'segment': {'t': 'text', 'text': 'hello there'}
        }
      ],
      'reactions': <Json>[],
      'actions': {'can_react': true, 'can_reply': true},
    };

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  final messenger = TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
  String? clipboard;
  late _Guild guild;
  late _Store store;

  setUp(() {
    clipboard = null;
    guild = _Guild();
    store = _Store(guild);
    setQuickReactionsFor(store, ['👍', '❤️', '👎', '😂', '😮', '😢']);
    messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
      if (call.method == 'Clipboard.setData') clipboard = (call.arguments as Map)['text'] as String;
      return null;
    });
  });
  tearDown(() => messenger.setMockMethodCallHandler(SystemChannels.platform, null));

  void tall(WidgetTester tester) {
    tester.view.physicalSize = const Size(1080, 2400);
    tester.view.devicePixelRatio = 2.5;
    addTearDown(tester.view.reset);
  }

  Future<void> longPressMessage(WidgetTester tester) async {
    await tester.pumpWidget(MaterialApp(
      theme: buildTheme(),
      home: Scaffold(body: ListView(children: [MessageTile(store: store, msg: _msg(), grouped: false)])),
    ));
    await tester.longPress(find.textContaining('hello there', findRichText: true));
    await tester.pumpAndSettle();
  }

  Future<void> host(WidgetTester tester, void Function(BuildContext) open) async {
    await tester.pumpWidget(MaterialApp(
      theme: buildTheme(),
      home: Scaffold(body: Builder(builder: (ctx) => Center(child: TextButton(onPressed: () => open(ctx), child: const Text('open'))))),
    ));
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
  }

  testWidgets('Settings’ switch reads and keeps Developer Mode in core', (tester) async {
    await tester.pumpWidget(MaterialApp(theme: buildTheme(), home: Scaffold(body: DeveloperModeTile(store: store))));
    await tester.pumpAndSettle();
    expect(tester.widget<SwitchListTile>(find.byType(SwitchListTile)).value, isFalse, reason: 'off by default');
    await tester.tap(find.text('Developer Mode'));
    await tester.pumpAndSettle();
    expect(guild.developer, isTrue);
    expect(tester.widget<SwitchListTile>(find.byType(SwitchListTile)).value, isTrue);
    await tester.tap(find.text('Developer Mode'));
    await tester.pumpAndSettle();
    expect(guild.developer, isFalse);
  });

  testWidgets('a message’s sheet: core’s Copy Text, and its ids at the foot with Developer Mode on', (tester) async {
    tall(tester);
    await longPressMessage(tester);
    expect(guild.targets(), [
      {'kind': 'message', 'group': 'g', 'author': 'ada', 'sent_at': _sentAt}
    ]);
    expect(find.text('Copy Text'), findsOneWidget);
    expect(find.text('Copy Author ID'), findsNothing, reason: 'Developer Mode is off');
    await tester.tap(find.text('Copy Text'));
    await tester.pumpAndSettle();
    expect(clipboard, 'hello there');
    expect(find.text('Reply'), findsNothing, reason: 'the sheet closed');

    guild.developer = true;
    await longPressMessage(tester);
    expect(find.text('Copy Text'), findsOneWidget);
    final reply = tester.getTopLeft(find.text('Reply')).dy;
    final stamp = tester.getTopLeft(find.text('Copy Message Timestamp')).dy;
    final author = tester.getTopLeft(find.text('Copy Author ID')).dy;
    expect(reply < stamp && stamp < author, isTrue, reason: 'the ids below the rest, in core’s order');
    await tester.tap(find.text('Copy Author ID'));
    await tester.pumpAndSettle();
    expect(clipboard, 'ada');
    expect(find.text('Copy Message Timestamp'), findsNothing, reason: 'the sheet closed');
  });

  testWidgets('a channel’s sheet ends with its ids while Developer Mode is on', (tester) async {
    tall(tester);
    final ch = {'id': 'general', 'name': 'general', 'kind': 'text', 'group': 'Z3JvdXA=', 'joined': true};
    await host(tester, (ctx) => showChannelSheet(ctx, store, ch));
    expect(find.text('Copy Channel ID'), findsNothing);
    Navigator.of(tester.element(find.text('#general'))).pop();
    await tester.pumpAndSettle();

    guild.developer = true;
    await host(tester, (ctx) => showChannelSheet(ctx, store, ch));
    expect(guild.targets().last, {'kind': 'channel', 'group': 'Z3JvdXA='});
    expect(find.text('Copy Channel ID'), findsOneWidget);
    await tester.tap(find.text('Copy Signal Group ID'));
    await tester.pumpAndSettle();
    expect(clipboard, 'Z3JvdXA=');
    expect(find.text('#general'), findsNothing, reason: 'the sheet closed');
  });

  testWidgets('something with no sheet of its own gets one only with something to copy', (tester) async {
    final cat = {'kind': 'category', 'server': 'srv', 'category': 'cat-1'};
    await host(tester, (ctx) => showCopySheet(ctx, store, cat, heading: 'TEXT CHANNELS'));
    expect(find.text('TEXT CHANNELS'), findsNothing, reason: 'nothing to copy with Developer Mode off');

    guild.developer = true;
    await host(tester, (ctx) => showCopySheet(ctx, store, cat, heading: 'TEXT CHANNELS'));
    expect(find.text('TEXT CHANNELS'), findsOneWidget);
    await tester.tap(find.text('Copy Category ID'));
    await tester.pumpAndSettle();
    expect(clipboard, 'cat-1');
    expect(find.text('TEXT CHANNELS'), findsNothing);
  });
}
