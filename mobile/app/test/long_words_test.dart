// The chats' screens in a language with longer words (the made-up one's are
// half as long again), on a small phone and a common one, with the text
// plain and doubled: nothing overflows, and no words of ours are cut short.
// Drawn in Roboto, as the test font is twice as wide; core's words are its
// host build's, and fakes are behind the rest.
import 'dart:io';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/dms.dart' show showNewMessage;
import 'package:signal_guilds/events.dart' show EventsScreen;
import 'package:signal_guilds/forum.dart' show ForumView;
import 'package:signal_guilds/gifs.dart' show GifSearchSettingsScreen;
import 'package:signal_guilds/inbox.dart' show InboxRow;
import 'package:signal_guilds/jump.dart';
import 'package:signal_guilds/language.dart';
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/pure.dart';
import 'package:signal_guilds/search.dart' show SearchScreen;
import 'package:signal_guilds/store.dart';
import 'package:signal_guilds/theme.dart';
import 'package:signal_guilds/threads.dart' show ThreadScreen;

const _at = 1765800000000;

final _post = {
  'id': 't',
  'server': 'srv',
  'group': 'f',
  'name': 'Which lamp',
  'preview': 'Mine broke',
  'created_by_name': 'Ada',
  'root_author': 'ada',
  'root_sent_at': _at,
  'last_at': _at,
  'count': 0,
  'archived': true,
  'tags': <String>[],
};

final _message = {
  'group': 'f',
  'author': 'ada',
  'author_name': 'Ada',
  'sent_at': _at,
  'body': 'Mine broke',
  'reactions': <Json>[],
  'actions': <String, dynamic>{},
};

class _Guild extends Fake implements Guild {
  @override
  Stream<Map<String, dynamic>> get changes => const Stream.empty();

  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async => switch (method) {
        'threads' => [_post],
        'thread_messages' => [_message],
        'gif_search_on' => true,
        'new_message_people' => [
            for (final n in ['Ada', 'Grace', 'Linus']) {'aci': n, 'name': n}
          ],
        _ => null,
      };

  @override
  Future<dynamic> callApart(String method, [Map<String, dynamic> params = const {}]) => call(method, params);
}

class _Store extends GuildStore {
  _Store() : super(_Guild()) {
    me = 'me';
    serverId = 'srv';
    channel = {'group': 'f', 'id': 'c', 'name': 'help', 'kind': 'forum', 'can_send': true, 'tags': <String>[]};
    tree = {'name': 'Night Owls', 'can': <String, dynamic>{}, 'caps': <String, dynamic>{}, 'categories': <Json>[]};
    events = [
      {
        'id': 'e',
        'name': 'Watch party',
        'status': 'scheduled',
        'start': _at,
        'end': _at + 7200000,
        'channel_name': 'general',
        'creator_name': 'Ada',
        'interested': 12,
        'can_manage': true,
      }
    ];
  }
  @override
  Future<Uint8List?> avatarOf(String aci) async => null;
}

void main() {
  final messenger = TestWidgetsFlutterBinding.ensureInitialized().defaultBinaryMessenger;
  const notify = MethodChannel('signal_guilds/notify');
  late Directory dir;

  setUpAll(() async {
    final roboto = FontLoader('Roboto');
    for (final weight in ['Regular', 'Medium', 'Bold']) {
      final bytes = File('${Platform.environment['FLUTTER_ROOT']}/bin/cache/artifacts/material_fonts/Roboto-$weight.ttf').readAsBytesSync();
      roboto.addFont(Future.value(ByteData.sublistView(bytes)));
    }
    await roboto.load();
  });
  setUp(() {
    dir = Directory.systemTemp.createTempSync('sg-long-words');
    messenger.setMockMethodCallHandler(notify, (_) async => null);
    Pure.startLanguage(dir.path, ['en-US']);
    AppLanguage.instance.load(dir.path);
    AppLanguage.instance.choose('en-XA');
  });
  tearDown(() {
    AppLanguage.instance.choose('en');
    messenger.setMockMethodCallHandler(notify, null);
    dir.deleteSync(recursive: true);
  });

  /// [name] on each phone at each text size: [draw]n, then [check]ed. (An
  /// overflow fails the test by itself.)
  void each(String name, Widget Function(_Store store) draw, void Function(WidgetTester t) check, {Future<void> Function(WidgetTester t)? first}) {
    for (final size in const [Size(320, 568), Size(390, 844)]) {
      for (final scale in const [1.0, 2.0]) {
        testWidgets('$name, ${size.width.round()} wide, text at $scale', (t) async {
          t.view.devicePixelRatio = 2;
          t.view.physicalSize = size * 2;
          t.platformDispatcher.textScaleFactorTestValue = scale;
          addTearDown(t.view.reset);
          addTearDown(t.platformDispatcher.clearAllTestValues);
          await t.pumpWidget(MaterialApp(theme: buildTheme(), home: draw(_Store())));
          await first?.call(t);
          await t.pumpAndSettle();
          check(t);
          await t.pumpWidget(const SizedBox());
          await t.pumpAndSettle(const Duration(seconds: 5));
        });
      }
    }
  }

  /// No words in [within] are cut, and there are some.
  void whole(WidgetTester t, Finder within) {
    final all = t.renderObjectList<RenderParagraph>(find.descendant(of: within, matching: find.byType(RichText), matchRoot: true)).toList();
    expect(all, isNotEmpty);
    for (final p in all) {
      expect(p.didExceedMaxLines, isFalse, reason: p.text.toPlainText());
    }
  }

  each('GIF search’s page', (s) => GifSearchSettingsScreen(store: s), (t) => whole(t, find.byType(AppBar)));
  each('a server’s events', (s) => EventsScreen(store: s), (t) => whole(t, find.byType(Card)));
  each('a forum’s post', (s) => Scaffold(body: ForumView(store: s)), (t) => whole(t, find.byType(Card)));
  each('a post without replies', (s) => ThreadScreen(store: s, thread: _post), (t) => whole(t, find.byKey(const ValueKey('thread-count'))));
  each(
      'a mention in the inbox',
      (_) => Scaffold(
              body: ListView(children: [
            InboxRow(
              item: {
                'message': {..._message, 'author_name': 'Ada'},
                'place': '#general · Night Owls',
                'why': Pure.chat('find', 'mentions'),
                'unread': true,
              },
              onJump: () {},
            )
          ])),
      (t) => whole(t, find.byType(InboxRow)));
  each(
      'the way back to the newest messages',
      (_) => Scaffold(body: Align(alignment: Alignment.bottomCenter, child: JumpToPresentBar(label: '[Ýööûû’ŕéé ṽîîééŵîîñĝ ööļðééŕ ɱééššååĝééš]', onTap: () {}))),
      (t) => whole(t, find.byType(JumpToPresentBar)));

  each('search’s page', (s) => SearchScreen(store: s, scope: 'srv', scopeName: 'Night Owls'), (t) {
    final row = find.ancestor(of: find.byType(FilterChip), matching: find.byType(SingleChildScrollView)).first;
    for (final chip in [find.byType(FilterChip), find.byType(ActionChip).first]) {
      final words = t.getRect(find.descendant(of: chip, matching: find.byType(RichText)).last), box = t.getRect(chip);
      expect(words.top - box.top, greaterThanOrEqualTo(4), reason: 'the chip is higher than its words');
      expect(box.bottom - words.bottom, greaterThanOrEqualTo(4));
      expect(box.bottom, lessThanOrEqualTo(t.getRect(row).bottom), reason: 'and not cut off below');
    }
  });

  // Under the keyboard and a list of commands there's less room than the
  // bar of unread messages takes.
  for (final high in const [0.0, 30.0, 400.0]) {
    each(
        'unread messages in a chat $high high',
        (_) => Scaffold(
              body: Align(
                alignment: Alignment.topCenter,
                child: SizedBox(
                  height: high,
                  child: JumpList(
                    jumps: ChatJumps(reverse: true),
                    messages: [_message],
                    unread: const {'count': 24, 'more': false, 'sent_at': _at},
                    onMarkRead: () {},
                    row: (_, __) => const SizedBox(height: 60, child: Text('hi')),
                  ),
                ),
              ),
            ),
        (t) => expect(t.getSize(find.byType(JumpList)).height, high));
  }

  each(
      'New Message',
      (s) => Scaffold(body: Builder(builder: (ctx) => TextButton(onPressed: () => showNewMessage(ctx, s), child: const Text('open')))),
      (t) => expect(find.byKey(const ValueKey('new-message-Ada')).hitTestable(), findsOneWidget, reason: 'someone to choose'),
      first: (t) => t.tap(find.text('open')));
}
