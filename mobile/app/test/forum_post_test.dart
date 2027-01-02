// A new forum post of ours on its way (forum.dart, threads.dart; DESIGN.md,
// New forum posts): in the list at once, faded, its state in place of who
// and how many; failed, Retry and Delete, for the post's first message in
// the outbox; opened, replies wait for it; deleted, its thread closes. A
// media post's tile has its upload over its cover, then Retry and Delete;
// a post that went without its thread says so. The native library isn't
// loaded under `flutter test`, so the store and the core are fakes.

import 'dart:async';
import 'dart:typed_data';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/drafts.dart' show ChatDrafts;
import 'package:signal_guilds/enter_key.dart';
import 'package:signal_guilds/forum.dart' show ForumView;
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/sending.dart';
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/theme.dart';
import 'package:signal_guilds/threads.dart' show ThreadScreen;

import 'sending_words.dart';

const _at = 1765800000000;

class _Guild extends Fake implements Guild {
  final calls = <String>[];
  List<Json> posts = [];
  List<Json> root = [];
  final _changes = StreamController<Json>.broadcast();

  @override
  Stream<Json> get changes => _changes.stream;
  void change(Json c) => _changes.add(c);

  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    switch (method) {
      case 'threads':
        return posts;
      case 'thread_messages':
        return root;
    }
    // (Whether a card can be held for its ids is asked too.)
    if (method != 'developer_mode') calls.add('$method ${params['group']} ${params['sent_at']}');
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
  Json? channel = {'group': 'f', 'kind': 'forum', 'name': 'help', 'can_send': true, 'tags': const ['Idea']};
  @override
  String? get group => channel?['group'] as String?;
  @override
  String? serverId = 's';
  @override
  List<Json> messages = [];
  @override
  List<Json> servers = [];
  @override
  Json? tree = {};
  @override
  int? actionsFor;
  @override
  List<Json> emoji = [];
  @override
  bool get isHome => false;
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
  bool can(String p) => false;
  @override
  Future<Uint8List?> attachmentBytes(Json a) async => null;
  @override
  Future<List<Json>> threads({String? group}) async => ((await guild.call('threads')) as List).cast<Json>();
  @override
  void addListener(VoidCallback listener) {}
  @override
  void removeListener(VoidCallback listener) {}
  @override
  Future<void> run(Future<dynamic> Function() f) async {
    await f();
  }
}

Json _state(String stage, {String? error, int done = 0, int total = 0, bool posted = false}) => withWords({
      'stage': stage,
      'done': done,
      'total': total,
      'measured': total > 0,
      'can_cancel': stage == 'preparing' || stage == 'uploading',
      if (error != null) 'error': error,
      if (posted) 'posted': true,
    });

/// Ours, as the core's threads() shows one not sent yet.
Json _post(Json sending) => {
      'id': 'p1',
      'name': 'Owl cam for the roof?',
      'group': 'f',
      'root_author': 'me',
      'root_sent_at': _at,
      'created_by_name': 'You',
      'count': 0,
      'last_at': _at,
      'archived': false,
      'can_manage': false,
      'tags': const ['Idea'],
      'preview': 'Something to watch on cloudy nights.',
      'sending': sending,
    };

final _sent = {
  'id': 'p0',
  'name': 'Stargazing on Fridays',
  'group': 'f',
  'root_author': 'ada',
  'root_sent_at': _at - 60000,
  'created_by_name': 'Ada',
  'count': 3,
  'last_at': _at - 60000,
  'archived': false,
  'can_manage': false,
  'tags': const <String>[],
  'preview': 'Whoever is up posts what they can see.',
};

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  late _Store store;

  setUp(() {
    store = _Store();
    Uploads.clear();
  });

  Future<void> forum(WidgetTester tester) async {
    await tester.pumpWidget(MaterialApp(theme: buildTheme(), home: ForumView(store: store)));
    await tester.pump();
  }

  double faded(WidgetTester tester, String text) =>
      tester.widget<Opacity>(find.ancestor(of: find.text(text, findRichText: true), matching: find.byType(Opacity)).first).opacity;

  testWidgets('a new post shows at once, faded; failed, it offers Retry and Delete', (tester) async {
    store.guild.posts = [_post(_state('sending')), _sent];
    await forum(tester);
    expect(find.text('Sending…'), findsOneWidget);
    expect(faded(tester, 'Owl cam for the roof?'), 0.5);
    expect(find.text('3 replies'), findsOneWidget, reason: 'a sent post keeps its count, in core\'s words');

    // The core's change for the post's message moves its card alone.
    Uploads.apply({'type': 'upload', 'group': 'f', 'sent_at': _at, 'sending': _state('failed', error: 'no network')});
    await tester.pump();
    expect(find.text('Couldn\'t send'), findsOneWidget);
    expect(find.byTooltip('Couldn\'t send: no network'), findsOneWidget);
    await tester.tap(find.text('Retry'));
    await tester.tap(find.text('Delete'));
    await tester.pump();
    expect(store.guild.calls, ['retry_send f $_at', 'discard_send f $_at'], reason: 'for its first message, as the outbox keeps it');
    expect(tester.takeException(), isNull);
  });

  testWidgets('tags filter as core does: any picked; none match, core’s words', (tester) async {
    store.channel = {...store.channel!, 'tags': const ['Idea', 'Question', 'Meta']};
    Json post(String id, String name, List<String> tags) => {..._sent, 'id': id, 'name': name, 'tags': tags};
    store.guild.posts = [post('a', 'Owl boxes', ['Idea']), post('b', 'Which lens?', ['Question']), post('c', 'Untagged', [])];
    await forum(tester);
    expect(find.text('New Post'), findsOneWidget);
    Future<void> chip(String t) async {
      await tester.tap(find.widgetWithText(FilterChip, t));
      await tester.pump();
    }

    bool shows(String name) => find.text(name, findRichText: true).evaluate().isNotEmpty;
    await chip('Idea');
    expect([shows('Owl boxes'), shows('Which lens?'), shows('Untagged')], [true, false, false]);
    await chip('Question');
    expect([shows('Owl boxes'), shows('Which lens?'), shows('Untagged')], [true, true, false], reason: 'either tag');
    await chip('Idea');
    await chip('Question');
    await chip('Meta');
    expect(find.text('No posts with those tags'), findsOneWidget);
    expect(find.text('Pick other tags, or none to see every post.'), findsOneWidget);
  });

  testWidgets('opened before it has gone, replies wait; deleted, its thread closes', (tester) async {
    final failed = _state('failed', error: 'no network');
    store.guild.posts = [_post(failed)];
    store.guild.root = [
      {
        'group': 'f',
        'author': 'me',
        'author_name': 'You',
        'is_me': true,
        'sent_at': _at,
        'spans': [
          {
            'segment': {'t': 'text', 'text': 'Owl cam for the roof?'}
          }
        ],
        'reactions': const <Json>[],
        'attachments': const <Json>[],
        'sending': failed,
      }
    ];
    await forum(tester);
    await tester.tap(find.text('Owl cam for the roof?', findRichText: true));
    for (var i = 0; i < 4; i++) {
      await tester.pump(const Duration(milliseconds: 200));
    }
    expect(find.byType(ThreadScreen), findsOneWidget);
    // Core's gate in the box's place, as on the computer.
    expect(find.descendant(of: find.byType(ThreadScreen), matching: find.byType(TextField)), findsNothing);
    expect(find.text('Replies open once the post has been sent.'), findsOneWidget);
    expect(find.descendant(of: find.byType(ThreadScreen), matching: find.text('Retry')), findsOneWidget);

    // Deleted: the core has neither the message nor its thread now.
    store.guild.posts = [];
    store.guild.root = [];
    store.guild.change({'type': 'messages', 'group': 'f'});
    for (var i = 0; i < 4; i++) {
      await tester.pump(const Duration(milliseconds: 200));
    }
    expect(find.byType(ThreadScreen), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('a media post shows at once, its upload over its cover; failed, Retry and Delete', (tester) async {
    store.channel = {'group': 'f', 'kind': 'media', 'name': 'gallery', 'can_send': true, 'tags': const ['Idea']};
    store.guild.posts = [
      {
        ..._post(_state('preparing')),
        'name': 'Saturn, first light',
        'preview': '',
        'cover': {'id': 'sending:$_at:0', 'content_type': 'image/png', 'file_name': 'saturn.png', 'size': 2000, 'kind': 'picture'},
      }
    ];
    await forum(tester);
    expect(find.text('Preparing…'), findsOneWidget, reason: 'its file being copied and read');
    expect(find.byKey(const ValueKey('send-cancel')), findsOneWidget);

    Uploads.apply({'type': 'upload', 'group': 'f', 'sent_at': _at, 'sending': _state('uploading', done: 1000, total: 2000)});
    await tester.pump();
    expect(find.text('50%'), findsOneWidget, reason: 'a small tile shows the figure alone');
    await tester.tap(find.byKey(const ValueKey('send-cancel')));

    Uploads.apply({'type': 'upload', 'group': 'f', 'sent_at': _at, 'sending': _state('failed', error: 'the upload stopped')});
    await tester.pump();
    expect(find.byTooltip('Couldn\'t send: the upload stopped'), findsOneWidget);
    await tester.tap(find.byTooltip('Retry'));
    await tester.tap(find.byTooltip('Delete'));
    await tester.pump();
    expect(store.guild.calls, ['cancel_send f $_at', 'retry_send f $_at', 'discard_send f $_at'], reason: 'for its first message');
    expect(tester.takeException(), isNull);
  });

  testWidgets('a media tile says who posted it, and its tags have a line of their own', (tester) async {
    store.channel = {'group': 'f', 'kind': 'media', 'name': 'gallery', 'can_send': true, 'tags': const ['sky']};
    const long = 'A Member With A Very Long Name Indeed';
    store.guild.posts = [
      for (final (i, (tags, by)) in const [(<String>[], 'Ada'), (['sky'], 'Ada'), (['sky', 'desk setups', 'sightings'], long)].indexed)
        {..._sent, 'id': 'p$i', 'name': 'Sky $i', 'tags': tags, 'count': 3, 'created_by_name': by},
    ];
    await forum(tester);
    final tiles = [for (var i = 0; i < 3; i++) tester.getRect(find.ancestor(of: find.text('Sky $i'), matching: find.byType(InkWell)).first)];
    expect(find.text('3 replies · Ada', findRichText: true), findsNWidgets(2), reason: 'as the computer\'s tile');
    // All the width there is, less the tile's 10 on either side.
    final tags = tester.getRect(find.text('sky, desk setups, sightings', findRichText: true));
    final by = tester.getRect(find.text('3 replies · $long', findRichText: true));
    expect(tiles[2].right - by.right, closeTo(10, 0.5), reason: 'a long name is cut at the tile\'s edge');
    expect(tags.right, lessThanOrEqualTo(tiles[2].right - 9.5));
    expect(by.top, greaterThanOrEqualTo(tags.bottom), reason: 'under its tags');
    expect(tester.takeException(), isNull);
  });

  for (final kind in ['forum', 'media']) {
    testWidgets('of many posts, only those near the view are made (their covers are fetched as they are): $kind', (tester) async {
      store.channel = {'group': 'f', 'kind': kind, 'name': 'gallery', 'can_send': true, 'tags': const ['Idea']};
      store.guild.posts = [
        for (var i = 0; i < 200; i++)
          {
            ..._post(const {}),
            'id': 'p$i',
            'name': 'Sky $i',
            'sending': null,
            'cover': {'id': 'c$i', 'content_type': 'image/png', 'file_name': 'sky.png', 'size': 2000, 'kind': 'picture'},
          }
      ];
      await forum(tester);
      expect(find.text('Sky 0'), findsOneWidget);
      expect(find.textContaining('Sky ', skipOffstage: false).evaluate().length, lessThan(40));
      // The end is there to scroll to, clear of New Post.
      await tester.scrollUntilVisible(find.text('Sky 199'), 2000, scrollable: find.byType(Scrollable).first, maxScrolls: 100);
      expect(find.text('Sky 0'), findsNothing);
      expect(tester.takeException(), isNull);
    });
  }

  testWidgets('a post that went without its thread says so, with Retry and Delete', (tester) async {
    const why = 'Posted, but the thread couldn\'t be made: missing permission send_messages';
    store.guild.posts = [_post(_state('failed', error: why, posted: true))];
    await forum(tester);
    expect(find.text('Couldn\'t make the thread'), findsOneWidget);
    expect(find.text('Couldn\'t send'), findsNothing);
    expect(find.byTooltip(why), findsOneWidget, reason: 'the reason alone: it says what happened');
    await tester.tap(find.text('Retry'));
    await tester.tap(find.text('Delete'));
    await tester.pump();
    expect(store.guild.calls, ['retry_send f $_at', 'discard_send f $_at']);
    expect(tester.takeException(), isNull);
  });
}
