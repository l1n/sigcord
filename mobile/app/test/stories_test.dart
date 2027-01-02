// Stories (lib/stories/): the list in core's order with the hidden ones
// folded away and the rail's ring; the viewer reporting each story viewed,
// moving on with a tap, sending a reply and one of the account's quick
// reactions, our own story's views and Delete; the composer sending a text
// story in the chosen style; a story reply's link in a chat. The native
// library isn't loaded under `flutter test`: the store and its core are
// fakes answering what these screens ask, and remembering what they sent.
import 'dart:async';
import 'dart:typed_data';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show MethodChannel;
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/emoji_use.dart' show setQuickReactionsFor;
import 'package:signal_guilds/enter_key.dart';
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/player.dart' show NativePlayer, Videos;
import 'package:signal_guilds/pure.dart';
import 'package:signal_guilds/special.dart';
import 'package:signal_guilds/stories/stories_screen.dart';
import 'package:signal_guilds/stories/story_composer.dart';
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/theme.dart';

Json _text(String author, String name, int at, String text, {bool viewed = false, bool me = false, Json? views}) => {
      'author': author,
      'sent_at': at,
      'is_me': me,
      'author_name': name,
      'title': me ? 'My Story' : name,
      'time': '2h',
      'body': {
        'kind': 'text',
        'text': text,
        'style': 'regular',
        'background': {'kind': 'color', 'color': 0xFF688BD4},
      },
      'text': {'font_px': 59.0, 'left': false, 'color': 0xFFFFFFFF, 'family': 'sans', 'bold': false},
      'what': text,
      'video': false,
      'allows_replies': true,
      'can_reply': !me,
      'reply_hint': 'Reply to $name',
      'viewed': viewed,
      'duration_ms': 5000,
      'expires_at': at + 86400000,
      'replies': 0,
      if (views != null) 'views': views,
    };

Json _row(String chat, String name, List<Json> stories, {bool unviewed = true, bool hidden = false}) =>
    {'chat': chat, 'name': name, 'aci': chat, 'is_group': false, 'unviewed': unviewed, 'newest_at': 1, 'time': '1h', 'stories': stories, 'start': 0, 'hidden': hidden};

class _Guild extends Fake implements Guild {
  final sent = <String>[];
  final posted = <Json>[];
  final changesCtl = StreamController<Map<String, dynamic>>.broadcast();
  bool on = true;
  Json view = {};

  _Guild() {
    view = {
      'on': true,
      'mine': [
        _text('me', 'You', 10, 'sunrise', me: true, views: {
          'count': 2,
          'label': '2 views',
          'by': [
            {'aci': 'ada', 'name': 'Ada', 'time': '1h'},
            {'aci': 'grace', 'name': 'Grace', 'time': '30m'},
          ],
          'receipts_on': true,
        }),
      ],
      'rows': [
        _row('grace', 'Grace', [_text('grace', 'Grace', 20, 'first from Grace'), _text('grace', 'Grace', 21, 'second from Grace')]),
        _row('ada', 'Ada', [_text('ada', 'Ada', 30, 'from Ada', viewed: true)], unviewed: false),
      ],
      'hidden': [
        _row('linus', 'Linus', [_text('linus', 'Linus', 40, 'from Linus')], hidden: true),
      ],
      'unviewed': 1,
      'view_receipts': true,
    };
  }

  @override
  Stream<Map<String, dynamic>> get changes => changesCtl.stream;

  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    switch (method) {
      case 'stories':
        return {...view, 'on': on};
      case 'story_view':
        sent.add('view ${params['author']} ${params['sent_at']}');
        return null;
      case 'story_reply':
        sent.add('reply ${params['author']} ${params['text']}');
        return 1;
      case 'story_react':
        sent.add('react ${params['author']} ${params['emoji']}');
        return 1;
      case 'story_delete':
        sent.add('delete ${params['sent_at']}');
        view = {...view, 'mine': <Json>[]};
        return null;
      case 'stories_on':
        on = params['on'] == true;
        return null;
      case 'story_hide':
        sent.add('hide ${params['chat']} ${params['hidden']}');
        return null;
      case 'story_backgrounds':
        return [
          {'kind': 'color', 'color': 0xFF688BD4},
          {'kind': 'color', 'color': 0xFF8687C1},
        ];
      case 'story_destinations':
        return [
          {'id': '00000000-0000-0000-0000-000000000000', 'name': 'My Story', 'detail': 'All Signal connections', 'is_group': false},
          {'id': 'family', 'name': 'Family', 'detail': 'Group story', 'is_group': true},
        ];
      case 'story_post':
        posted.add(params);
        return [99];
    }
    return null;
  }
}

class _Store extends Fake implements GuildStore {
  @override
  late final enterKey = EnterKey((_, [__ = const {}]) async => false, () {});
  @override
  final _Guild guild = _Guild();
  @override
  String me = 'me';
  @override
  String myName = 'You';
  @override
  Future<Uint8List?> avatarOf(String aci) async => null;
  @override
  Future<Uint8List?> attachmentBytes(Json a) async => null;
  @override
  List<Json> emoji = [];
  @override
  List<Json>? segmentsOf(String text) => null;
}

Widget _app(Widget child) => MaterialApp(theme: ThemeData(colorScheme: ColorScheme.dark(primary: Palette.accent)), home: child);

void main() {
  late _Store store;
  setUp(() {
    store = _Store();
    setQuickReactionsFor(store, ['🔥', '👍', '❤️', '😂', '🙏', '🎉']);
  });

  testWidgets('the list keeps core order, folds the hidden away, and the rail rings', (t) async {
    await t.pumpWidget(_app(Scaffold(body: Column(children: [StoriesRailButton(store: store), Expanded(child: StoriesScreen(store: store))]))));
    await t.pumpAndSettle();
    expect(find.byKey(const ValueKey('stories-unviewed')), findsOneWidget);
    expect(find.text('My Stories'), findsOneWidget);
    expect(find.text('2 views'), findsOneWidget);
    final grace = t.getTopLeft(find.byKey(const ValueKey('story-row-grace'))).dy;
    final ada = t.getTopLeft(find.byKey(const ValueKey('story-row-ada'))).dy;
    expect(grace, lessThan(ada));
    // The ring is a word to whom can't see it, the computer's.
    for (final (row, unviewed) in [('grace', true), ('ada', false)]) {
      expect(t.getSemantics(find.byKey(ValueKey('story-row-$row'))).label.contains('\nnew, '), unviewed, reason: row);
    }
    expect(find.byKey(const ValueKey('story-row-linus')), findsNothing);
    await t.tap(find.byKey(const ValueKey('stories-hidden-toggle')));
    await t.pumpAndSettle();
    expect(find.byKey(const ValueKey('story-row-linus')), findsOneWidget);

    // Hide Ada's: a long press, then Signal's question.
    await t.longPress(find.byKey(const ValueKey('story-row-ada')));
    await t.pumpAndSettle();
    await t.tap(find.byKey(const ValueKey('story-hide')));
    await t.pumpAndSettle();
    // The question from core: hiding deletes nothing, so not red.
    expect(find.text('Hide story?'), findsOneWidget);
    expect(find.textContaining('New story updates from Ada'), findsOneWidget);
    expect(t.widget<FilledButton>(find.byKey(const ValueKey('confirm-action'))).style, isNull);
    await t.tap(find.byKey(const ValueKey('confirm-action')));
    await t.pumpAndSettle();
    expect(store.guild.sent, contains('hide ada true'));

    // Off: the rail's button goes, the list says so.
    await t.tap(find.byKey(const ValueKey('stories-menu')));
    await t.pumpAndSettle();
    await t.tap(find.byKey(const ValueKey('stories-turn-off')));
    await t.pumpAndSettle();
    expect(find.textContaining('You will no longer be able to share or view stories'), findsOneWidget);
    // Red: the stories we shared lately go. Cancel leaves them on.
    expect(t.widget<FilledButton>(find.byKey(const ValueKey('confirm-action'))).style?.backgroundColor?.resolve({}), Palette.dangerFill);
    await t.tap(find.text('Cancel'));
    await t.pumpAndSettle();
    expect(find.byKey(const ValueKey('stories-off')), findsNothing);
    await t.tap(find.byKey(const ValueKey('stories-menu')));
    await t.pumpAndSettle();
    await t.tap(find.byKey(const ValueKey('stories-turn-off')));
    await t.pumpAndSettle();
    await t.tap(find.byKey(const ValueKey('confirm-action')));
    await t.pumpAndSettle();
    expect(find.byKey(const ValueKey('stories-off')), findsOneWidget);
    expect(find.byKey(const ValueKey('open-stories')), findsNothing);
  });

  testWidgets('the viewer reports views, moves on a tap, replies and reacts', (t) async {
    await t.pumpWidget(_app(Builder(builder: (context) => Scaffold(body: Center(child: TextButton(onPressed: () => showStories(context, store), child: const Text('open')))))));
    await t.tap(find.text('open'));
    await t.pumpAndSettle();
    await t.tap(find.byKey(const ValueKey('story-row-grace')));
    await t.pump();
    await t.pump(const Duration(milliseconds: 300));
    expect(find.text('first from Grace'), findsOneWidget);
    expect(store.guild.sent, contains('view grace 20'));

    // A tap on the right: the next one.
    final stage = find.byKey(const ValueKey('story-stage'));
    final r = t.getRect(stage);
    await t.tapAt(Offset(r.left + r.width * 0.8, r.center.dy));
    await t.pump(const Duration(milliseconds: 100));
    expect(find.text('second from Grace'), findsOneWidget);
    expect(store.guild.sent, contains('view grace 21'));

    // A reply, and a reaction from the account's quick reactions.
    await t.tap(find.byKey(const ValueKey('story-reply-field')));
    await t.pump(const Duration(milliseconds: 100));
    expect(find.byKey(const ValueKey('story-react-🔥')), findsOneWidget);
    // The keyboard's Enter starts a line, as in a chat.
    expect(t.testTextInput.setClientArgs!['inputAction'], 'TextInputAction.newline');
    await t.enterText(find.byKey(const ValueKey('story-reply-field')), 'lovely');
    await t.pump();
    await t.tap(find.byKey(const ValueKey('story-reply-send')));
    await t.pump(const Duration(milliseconds: 100));
    expect(store.guild.sent, contains('reply grace lovely'));
    await t.tap(find.byKey(const ValueKey('story-reply-field')));
    await t.pump(const Duration(milliseconds: 100));
    await t.tap(find.byKey(const ValueKey('story-react-🔥')));
    await t.pump(const Duration(milliseconds: 100));
    expect(store.guild.sent, contains('react grace 🔥'));
    await t.pump(const Duration(seconds: 3));
  });

  // Android's "Remove animations" (or its animation scales off) and iOS's
  // Reduce Motion set Flutter's disableAnimations, which runs an ordinary
  // AnimationController at 5% of its time: each story would be gone in a
  // quarter of a second. A story's time is a timer, kept whole.
  testWidgets('each story keeps its time with animations off', (t) async {
    t.platformDispatcher.accessibilityFeaturesTestValue = const FakeAccessibilityFeatures(disableAnimations: true);
    addTearDown(t.platformDispatcher.clearAccessibilityFeaturesTestValue);
    await t.pumpWidget(_app(Builder(builder: (context) => Scaffold(body: Center(child: TextButton(onPressed: () => showStories(context, store), child: const Text('open')))))));
    await t.tap(find.text('open'));
    await t.pumpAndSettle();
    await t.tap(find.byKey(const ValueKey('story-row-grace')));
    await t.pump();
    await t.pump(const Duration(milliseconds: 300));
    expect(find.text('first from Grace'), findsOneWidget);
    // Its 5 s, as Signal's: still there just before, the next just after.
    await t.pump(const Duration(milliseconds: 4400));
    expect(find.text('first from Grace'), findsOneWidget);
    expect(store.guild.sent.where((s) => s.startsWith('view grace 21')), isEmpty);
    await t.pump(const Duration(milliseconds: 400));
    await t.pump();
    expect(find.text('second from Grace'), findsOneWidget);
    expect(store.guild.sent, contains('view grace 21'));
    await t.tap(find.byKey(const ValueKey('story-close')));
    await t.pumpAndSettle();
  });

  testWidgets('our own story shows who viewed it, and deletes for everyone', (t) async {
    await t.pumpWidget(_app(Builder(builder: (context) => Scaffold(body: Center(child: TextButton(onPressed: () => showStories(context, store), child: const Text('open')))))));
    await t.tap(find.text('open'));
    await t.pumpAndSettle();
    await t.tap(find.byKey(const ValueKey('my-story-0')));
    await t.pump();
    await t.pump(const Duration(milliseconds: 300));
    expect(find.text('sunrise'), findsOneWidget);
    expect(store.guild.sent.where((s) => s.startsWith('view me')), isEmpty);
    await t.tap(find.byKey(const ValueKey('story-views')));
    await t.pump(const Duration(milliseconds: 400));
    expect(find.byKey(const ValueKey('story-viewer-ada')), findsOneWidget);
    expect(find.byKey(const ValueKey('story-viewer-grace')), findsOneWidget);
    Navigator.of(t.element(find.byKey(const ValueKey('story-viewer-ada')))).pop();
    await t.pump(const Duration(milliseconds: 400));
    await t.tap(find.byKey(const ValueKey('story-delete')));
    await t.pump(const Duration(milliseconds: 400));
    expect(find.text('Delete this story?'), findsOneWidget);
    await t.tap(find.byKey(const ValueKey('confirm-action')));
    await t.pumpAndSettle();
    expect(store.guild.sent, contains('delete 10'));
  });

  testWidgets('the composer sends a text story in the chosen style', (t) async {
    await t.pumpWidget(_app(StoryComposer(store: store)));
    await t.pumpAndSettle();
    expect(find.byKey(const ValueKey('story-send')), findsOneWidget);
    await t.enterText(find.byKey(const ValueKey('story-compose-text')), 'Out for a walk');
    await t.tap(find.byKey(const ValueKey('story-style')));
    await t.tap(find.byKey(const ValueKey('story-style')));
    await t.tap(find.byKey(const ValueKey('story-bg-1')));
    await t.tap(find.byKey(const ValueKey('story-text-bg')));
    await t.tap(find.byKey(const ValueKey('story-to-Family')));
    await t.pump();
    await t.tap(find.byKey(const ValueKey('story-send')));
    await t.pumpAndSettle();
    expect(store.guild.posted, hasLength(1));
    final p = store.guild.posted.single;
    final d = (p['draft'] as Map).cast<String, dynamic>();
    expect(d['kind'], 'text');
    expect(d['text'], 'Out for a walk');
    expect(d['style'], 'serif');
    expect(d['background'], {'kind': 'color', 'color': 0xFF8687C1});
    // White text on a white fill: core's story_text_colors darkens it.
    expect(d['text_background'], 0xFFFFFFFF);
    expect(d['color'], 0xFF000000);
    expect(p['to'], ['00000000-0000-0000-0000-000000000000', 'family']);
  });

  testWidgets('the composer draws core’s styles, hint and count', (t) async {
    await t.pumpWidget(_app(StoryComposer(store: store)));
    await t.pumpAndSettle();
    final w = Pure.storyComposeWords;
    final styles = (w['styles'] as List).cast<Map>();
    expect(find.text('Aa · ${styles[0]['label']}'), findsOneWidget);
    await t.tap(find.byKey(const ValueKey('story-style')));
    await t.pump();
    expect(find.text('Aa · ${styles[1]['label']}'), findsOneWidget);
    expect(find.text(w['text_hint'] as String), findsOneWidget);
    // No count until the text nears Signal's end; then core's.
    await t.enterText(find.byKey(const ValueKey('story-compose-text')), 'x' * 650);
    await t.pump();
    expect(find.text(Pure.storyTextCount(650)!), findsOneWidget);
  });

  // Android's photo picker hands over a copy named by its media id
  // ("1000000078.mp4"): the composer names a video by its kind and length,
  // core's words, as iOS and the computer do, never by that name.
  testWidgets('a picked video goes by its kind and length, never the picker’s name for it', (t) async {
    final messenger = t.binding.defaultBinaryMessenger;
    const files = MethodChannel('signal_guilds/files');
    messenger.setMockMethodCallHandler(files, (call) async => call.method == 'pick'
        ? {'path': '/tmp/sg-test/1000000078.mp4', 'name': '1000000078.mp4', 'size': 2048, 'mime': 'video/mp4'}
        : null);
    messenger.setMockMethodCallHandler(NativePlayer.channel, (call) async => call.method == 'probe' ? {'duration_ms': 4000, 'width': 360, 'height': 640} : null);
    addTearDown(() {
      messenger.setMockMethodCallHandler(files, null);
      messenger.setMockMethodCallHandler(NativePlayer.channel, null);
      Videos.forget();
    });
    await t.pumpWidget(_app(StoryComposer(store: store)));
    await t.pumpAndSettle();
    await t.tap(find.byKey(const ValueKey('story-pick-file')));
    await t.pumpAndSettle();
    final label = t.widget<Text>(find.byKey(const ValueKey('story-file-label'))).data;
    expect(label, Pure.storyFileLabel(video: true, length: const Duration(seconds: 4)));
    expect(label, 'Video · 0:04');
    expect(find.textContaining('1000000078'), findsNothing, reason: 'the picker’s name for it');
    expect(find.byKey(const ValueKey('story-caption')), findsNothing, reason: 'a video goes without a caption');
  });

  testWidgets("a story reply's line links to the story", (t) async {
    await t.pumpWidget(_app(Scaffold(
      body: SpecialPart(store: store, special: {
        'kind': 'story_reply',
        'icon': '',
        'title': '',
        'text': 'Replied to your story',
        'summary': '',
        'story': {'author': 'me', 'sent_at': 10, 'label': 'You · Story', 'what': 'sunrise'},
      }),
    )));
    expect(find.text('You · Story'), findsOneWidget);
    await t.tap(find.byKey(const ValueKey('story-quote')));
    await t.pump();
    await t.pump(const Duration(milliseconds: 300));
    expect(find.text('sunrise'), findsWidgets);
    await t.pump(const Duration(seconds: 6));
    await t.pumpAndSettle();
  });
}
