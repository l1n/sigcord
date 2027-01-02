// The message view (DESIGN.md, The message view): the phone draws what
// core puts on each message and does no deciding of its own. The actions
// sheet offers what `actions` allows; rows group as `grouped` says, in a
// thread too, where our own messages can be edited; `jumbo` emoji are big;
// links and group mentions are core's spans; a link card shows core's site
// and title; a file is what its `kind` says, never its name. The native
// library isn't loaded under `flutter test`, so the store and core are
// fakes.

import 'dart:async';
import 'dart:typed_data';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/attachments.dart' show AttachmentView;
import 'package:signal_guilds/commands.dart' show showSelectMenu;
import 'package:signal_guilds/dms.dart' show PersonAvatar;
import 'package:signal_guilds/drafts.dart' show ChatDrafts;
import 'package:signal_guilds/emoji.dart' show EmojiText;
import 'package:signal_guilds/enter_key.dart';
import 'package:signal_guilds/messages.dart' show MessageTile;
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/player.dart' show InlineVideo;
import 'package:signal_guilds/pure.dart';
import 'package:signal_guilds/rich.dart';
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/theme.dart';
import 'package:signal_guilds/threads.dart' show ThreadScreen;

const _at = 1765800000000;

class _Guild extends Fake implements Guild {
  final calls = <String>[];
  List<Json> thread = [];
  final _changes = StreamController<Json>.broadcast();

  @override
  Stream<Json> get changes => _changes.stream;

  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    switch (method) {
      case 'threads':
        return const <Json>[];
      case 'thread_messages':
        return thread;
    }
    calls.add('$method ${params['sent_at']} ${params['text']}');
    return null;
  }
}

class _Store extends Fake implements GuildStore {
  @override
  final drafts = ChatDrafts();
  @override
  late final enterKey = EnterKey((_, [__ = const {}]) async => false, () {});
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
  // No rules to agree to (the thread's gate asks).
  @override
  Json? get tree => null;
  @override
  List<Json> get allChannels => [channel!];
  @override
  DateTime? get timedOutUntil => null;
  @override
  List<Json> get memberList => const [];
  @override
  List<Json> attachmentsOf(Json msg) => ((msg['attachments'] as List?) ?? const []).cast<Json>();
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

  final deleted = <int>[];
  @override
  Future<void> deleteMessage(Json msg) async => deleted.add(msg['sent_at'] as int);
}

Json _text(String t) => {
      'segment': {'t': 'text', 'text': t}
    };

/// A message as core's view has it, with [actions] (all off by default).
Json _msg(String text, {String author = 'ada', int at = _at, Map<String, bool> actions = const {}, bool grouped = false, List<Json>? spans}) => {
      'group': 'g',
      'author': author,
      'author_name': author == 'me' ? 'You' : 'Ada',
      'author_color': null,
      'is_me': author == 'me',
      'sent_at': at,
      'body': text,
      'source': text,
      'spans': spans ?? [_text(text)],
      'reactions': const <Json>[],
      'attachments': const <Json>[],
      'actions': actions,
      'grouped': grouped,
    };

const _all = {'can_reply': true, 'can_edit': true, 'can_delete': true, 'can_pin': true, 'can_thread': true, 'can_report': true, 'can_react': true};

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  late _Store store;
  setUp(() => store = _Store());

  Future<void> tile(WidgetTester tester, Json msg) async {
    await tester.pumpWidget(MaterialApp(
      theme: buildTheme(),
      home: Scaffold(body: ListView(children: [MessageTile(store: store, msg: msg, grouped: false, onEdit: (_) {})])),
    ));
    await tester.pump();
  }

  Future<void> sheet(WidgetTester tester, Json msg) async {
    await tile(tester, msg);
    await tester.longPress(find.textContaining(msg['body'] as String, findRichText: true));
    await tester.pumpAndSettle();
  }

  void tall(WidgetTester tester) {
    tester.view.physicalSize = const Size(1080, 3200);
    tester.view.devicePixelRatio = 2;
    addTearDown(tester.view.reset);
  }

  testWidgets('the sheet offers what core’s actions allow', (tester) async {
    tall(tester);
    await sheet(tester, _msg('all of it', author: 'me', actions: _all));
    for (final t in ['Reply', 'Edit Message', 'Pin Message', 'Create Thread', 'Report Message', 'Delete Message']) {
      expect(find.text(t), findsOneWidget, reason: t);
    }
    expect(find.byIcon(Icons.add_reaction_outlined), findsOneWidget, reason: 'reacting allowed');
  });

  testWidgets('Delete Message asks first, ours too, with the question from core; Cancel deletes nothing', (tester) async {
    tall(tester);
    for (final (who, at) in [('me', _at), ('ada', _at + 1)]) {
      final msg = _msg('delete me $who', author: who, at: at, actions: _all);
      final ask = Pure.deleteMessageConfirm(msg['author_name'] as String, who == 'me');
      await sheet(tester, msg);
      await tester.tap(find.text('Delete Message'));
      await tester.pumpAndSettle();
      expect(find.text(ask['title'] as String), findsOneWidget, reason: who);
      expect(find.text(ask['body'] as String), findsOneWidget, reason: who);
      expect((ask['body'] as String).contains('Ada'), who == 'ada', reason: 'someone else’s names them');
      final button = find.byKey(const ValueKey('confirm-action'));
      expect(tester.widget<FilledButton>(button).style?.backgroundColor?.resolve({}), Palette.dangerFill);
      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();
      expect(store.deleted, isEmpty, reason: who);

      await tester.longPress(find.textContaining(msg['body'] as String, findRichText: true));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Delete Message'));
      await tester.pumpAndSettle();
      await tester.tap(button);
      await tester.pumpAndSettle();
      expect(store.deleted, [at], reason: who);
      store.deleted.clear();
    }
  });

  testWidgets('and nothing core doesn’t allow', (tester) async {
    tall(tester);
    // Ours, where core allows none of it (timed out, say): Copy is the
    // sheet's own and stays. Reply is core's (can_reply): its composer is
    // closed here, so it had nowhere to go.
    await sheet(tester, _msg('none of it', author: 'me'));
    for (final t in ['Reply', 'Edit Message', 'Pin Message', 'Unpin Message', 'Create Thread', 'Report Message', 'Delete Message']) {
      expect(find.text(t), findsNothing, reason: t);
    }
    expect(find.byIcon(Icons.add_reaction_outlined), findsNothing);
    expect(find.byType(BottomSheet), findsOneWidget, reason: 'the sheet is open');
  });

  testWidgets('the avatar is the person’s; the role colour is the name’s', (tester) async {
    await tile(tester, {..._msg('hello'), 'author_color': 0xaa00ff});
    final avatar = tester.widget<CircleAvatar>(find.descendant(of: find.byType(PersonAvatar), matching: find.byType(CircleAvatar)));
    expect(avatar.backgroundColor, avatarColor('ada'), reason: 'coloured by account (core’s avatar_index), as Discord’s');
    final name = tester.widget<EmojiText>(find.byWidgetPredicate((w) => w is EmojiText && w.text == 'Ada'));
    expect(name.style?.color, const Color(0xFFAA00FF));
  });

  testWidgets('jumbo is core’s word for big emoji', (tester) async {
    await tile(tester, {..._msg('🦉🦉'), 'jumbo': true});
    expect(tester.widget<MessageText>(find.byType(MessageText)).size, 48);
    await tile(tester, _msg('🦉 and words'));
    expect(tester.widget<MessageText>(find.byType(MessageText)).size, 22);
  });

  testWidgets('links and group mentions are where core marked them', (tester) async {
    final spans = [
      _text('see '),
      {..._text('https://a.org/x'), 'link': 'https://a.org/x'},
      _text('. not a link: https://b.org, and '),
      {..._text('@Night Shift'), 'group': 0},
    ];
    await tester.pumpWidget(MaterialApp(
      theme: buildTheme(),
      home: Scaffold(
          body: MessageText(store: store, spans: spans, groupMentions: const [
        {'name': 'Night Shift', 'color': 0xaa00ff}
      ])),
    ));
    final rich = tester.widget<RichText>(find.byType(RichText).first);
    final parts = <TextSpan>[];
    rich.text.visitChildren((s) {
      if (s is TextSpan && s.text != null) parts.add(s);
      return true;
    });
    TextSpan part(String t) => parts.firstWhere((s) => s.text == t);
    expect(part('https://a.org/x').recognizer, isNotNull, reason: 'core’s link opens');
    expect(part('. not a link: https://b.org, and ').recognizer, isNull, reason: 'no matching of its own');
    expect(part('@Night Shift').style?.color, const Color(0xFFAA00FF), reason: 'in its role’s colour');
  });

  testWidgets('a link card shows core’s site and title', (tester) async {
    Future<void> card(Json p) => tester.pumpWidget(MaterialApp(theme: buildTheme(), home: Scaffold(body: LinkPreviewCard(store: store, p: p))));
    await card({'url': 'https://www.example.org/owls', 'title': 'Owls', 'host': 'example.org', 'display_title': 'Owls'});
    expect(find.text('example.org'), findsOneWidget);
    expect(find.text('Owls', findRichText: true), findsOneWidget);
    // No title: the link is the title, under its site.
    await card({'url': 'https://www.example.org/owls', 'title': '', 'host': 'example.org', 'display_title': 'https://www.example.org/owls'});
    expect(find.text('example.org'), findsOneWidget);
    expect(find.text('https://www.example.org/owls', findRichText: true), findsOneWidget);
  });

  testWidgets('a file is what its kind says, not what its name says', (tester) async {
    const clip = {'id': 'c1', 'content_type': 'application/octet-stream', 'file_name': 'clip.mp4', 'size': 2000, 'kind': 'file'};
    await tester.pumpWidget(MaterialApp(theme: buildTheme(), home: Scaffold(body: AttachmentView(store: store, a: clip))));
    expect(find.byType(InlineVideo), findsNothing);
    expect(find.text('clip.mp4'), findsOneWidget);
  });

  testWidgets('a select menu asks what core says it takes', (tester) async {
    List<String>? got;
    final menu = {
      'id': 'm',
      'label': 'Pick nights',
      'options': [
        for (final d in ['Fri', 'Sat', 'Sun']) {'value': d.toLowerCase(), 'label': d}
      ],
      'min': 1,
      'max': 2,
      'rule': 'Pick 1 to 2',
      'max_picks': 2,
    };
    await tester.pumpWidget(MaterialApp(
      theme: buildTheme(),
      home: Scaffold(
          body: Builder(
              builder: (ctx) => TextButton(onPressed: () async => got = await showSelectMenu(ctx, store, menu), child: const Text('open')))),
    ));
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    expect(find.text('Pick 1 to 2'), findsOneWidget);
    for (final d in ['Fri', 'Sat', 'Sun']) {
      await tester.tap(find.text(d, findRichText: true));
      await tester.pump();
    }
    final sun = find.ancestor(of: find.text('Sun', findRichText: true), matching: find.byType(CheckboxListTile));
    expect(tester.widget<CheckboxListTile>(sun).value, isFalse, reason: 'a third is more than it takes');
    await tester.tap(find.text('Send'));
    await tester.pumpAndSettle();
    expect(got, ['fri', 'sat']);
  });

  testWidgets('a thread groups as core says, and our own message is edited there', (tester) async {
    store.guild.thread = [
      _msg('the root', at: _at),
      _msg('first reply', author: 'me', at: _at + 1000),
      _msg('second reply', author: 'me', at: _at + 2000, grouped: true, actions: _all),
    ];
    tall(tester);
    const thread = {'id': 't1', 'name': 'Owls', 'group': 'g', 'root_author': 'ada', 'root_sent_at': _at, 'archived': false, 'can_manage': false};
    await tester.pumpWidget(MaterialApp(theme: buildTheme(), home: ThreadScreen(store: store, thread: thread)));
    for (var i = 0; i < 3; i++) {
      await tester.pump(const Duration(milliseconds: 100));
    }
    expect(find.text('You', findRichText: true), findsOneWidget, reason: 'the second reply goes under the first');

    await tester.longPress(find.textContaining('second reply', findRichText: true));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Edit Message'));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('thread-editing')), findsOneWidget);
    final field = find.descendant(of: find.byType(ThreadScreen), matching: find.byType(TextField));
    expect(tester.widget<TextField>(field).controller?.text, 'second reply');
    await tester.enterText(field, 'second reply, edited');
    await tester.tap(find.byTooltip('Save edit'));
    await tester.pump();
    expect(store.guild.calls.where((c) => c.startsWith('edit ')), ['edit ${_at + 2000} second reply, edited']);
    expect(find.byKey(const ValueKey('thread-editing')), findsNothing);
  });

  testWidgets('an archived thread is read-only: its sheet offers no Reply, reaction or edit, as core’s actions say', (tester) async {
    // What core's thread view leaves once it's archived
    // (views::message::read_only): taking ours back and pinning stay.
    const readOnly = {'can_delete': true, 'can_pin': true};
    store.guild.thread = [
      _msg('the root', at: _at, actions: const {'can_pin': true, 'can_report': true}),
      _msg('my reply', author: 'me', at: _at + 1000, actions: readOnly),
    ];
    tall(tester);
    Future<void> open(bool archived) async {
      final thread = {'id': 't1', 'name': 'Owls', 'group': 'g', 'root_author': 'ada', 'root_sent_at': _at, 'archived': archived, 'can_manage': false};
      await tester.pumpWidget(MaterialApp(theme: buildTheme(), home: ThreadScreen(store: store, thread: thread)));
      for (var i = 0; i < 3; i++) {
        await tester.pump(const Duration(milliseconds: 100));
      }
    }

    await open(true);
    // Its composer is closed: core's gate in its place, as on the computer.
    expect(find.descendant(of: find.byType(ThreadScreen), matching: find.byType(TextField)), findsNothing);
    expect(find.text("This thread is archived. It's read-only until someone who manages it unarchives it."), findsOneWidget);
    expect(find.text('Unarchive'), findsNothing, reason: "we don't manage it");
    for (final body in ['my reply', 'the root']) {
      await tester.longPress(find.textContaining(body, findRichText: true));
      await tester.pumpAndSettle();
      for (final t in ['Reply', 'Edit Message', 'Create Thread']) {
        expect(find.text(t), findsNothing, reason: '$body: $t');
      }
      expect(find.byIcon(Icons.add_reaction_outlined), findsNothing, reason: body);
      expect(find.text('Pin Message'), findsOneWidget, reason: body);
      expect(find.text('Delete Message'), body == 'my reply' ? findsOneWidget : findsNothing);
      await tester.tapAt(const Offset(10, 10));
      await tester.pumpAndSettle();
    }

    // Unarchived, core offers them again, and Reply goes in the thread.
    store.guild.thread = [_msg('the root', at: _at, actions: _all), _msg('my reply', author: 'me', at: _at + 1000, actions: _all)];
    await tester.pumpWidget(const SizedBox());
    await open(false);
    await tester.longPress(find.textContaining('the root', findRichText: true));
    await tester.pumpAndSettle();
    expect(find.byIcon(Icons.add_reaction_outlined), findsOneWidget);
    await tester.tap(find.text('Reply'));
    await tester.pumpAndSettle();
    expect(find.textContaining('Replying to '), findsOneWidget);
  });
}
