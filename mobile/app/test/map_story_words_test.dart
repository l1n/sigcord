// Stories and the friend map's pages in a language with longer words (the
// made-up one's are half as long again, and each phrase of core's is in
// brackets), on a small phone and a common one, with the text plain and
// doubled: every word on them is core's, none is cut short, and nothing
// overflows.
import 'dart:io';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/emoji_use.dart' show setQuickReactionsFor;
import 'package:signal_guilds/enter_key.dart';
import 'package:signal_guilds/friend_map.dart' show FriendMapScreen;
import 'package:signal_guilds/language.dart';
import 'package:signal_guilds/location_disclosure.dart';
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/pure.dart';
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/stories/stories_screen.dart';
import 'package:signal_guilds/stories/story_composer.dart';
import 'package:signal_guilds/theme.dart';

import 'friend_map_test.dart' show FakeSource, enabledView;

/// What isn't core's: names, what people wrote, and Flutter's own.
const _theirs = ['Show menu', 'Ada', 'Grace', 'sunrise', 'OpenStreetMap', 'contributors', 'Studio', 'Aa'];

Json _story(String author, int at, {bool me = false, Json? views, int replies = 0}) => {
      'author': author,
      'sent_at': at,
      'is_me': me,
      'author_name': author,
      'title': me ? '[My Story]' : author,
      'time': '[2h]',
      'body': {
        'kind': 'text',
        'text': 'sunrise',
        'style': 'regular',
        'background': {'kind': 'color', 'color': 0xFF688BD4},
      },
      'text': {'font_px': 59.0, 'left': false, 'color': 0xFFFFFFFF, 'family': 'sans', 'bold': false},
      'what': 'sunrise',
      'video': false,
      'can_reply': !me,
      'viewed': false,
      'duration_ms': 60000,
      'expires_at': at + 86400000,
      'replies': replies,
      if (views != null) 'views': views,
    };

Json _row(String name, {bool hidden = false}) =>
    {'chat': name, 'name': name, 'aci': name, 'is_group': false, 'unviewed': true, 'newest_at': 1, 'time': '[1h]', 'stories': [_story(name, 20, replies: 3)], 'start': 0, 'hidden': hidden};

class _Guild extends Fake implements Guild {
  bool on = true;

  @override
  Stream<Map<String, dynamic>> get changes => const Stream.empty();

  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async => switch (method) {
        'stories' => {
            'on': on,
            'mine': [
              _story('me', 10, me: true, replies: 2, views: {'count': 0, 'label': '[Views off]', 'by': <Json>[], 'receipts_on': false}),
            ],
            'rows': [_row('Ada')],
            'hidden': [_row('Grace', hidden: true)],
            'unviewed': 1,
          },
        'story_backgrounds' => [
            {'kind': 'color', 'color': 0xFF688BD4}
          ],
        'story_destinations' => [
            {'id': 'mine', 'name': '[My Story]', 'detail': '[All]', 'is_group': false}
          ],
        'story_post' || 'story_reply' || 'story_react' => throw '[It didn’t go.]',
        _ => null,
      };
}

class _Store extends Fake implements GuildStore {
  @override
  late final enterKey = EnterKey((_, [__ = const {}]) async => false, () {});
  @override
  final _Guild guild = _Guild();
  @override
  String me = 'me';
  @override
  String myName = '';
  @override
  Future<Uint8List?> avatarOf(String aci) async => null;
  @override
  Future<Uint8List?> attachmentBytes(Json a) async => null;
  @override
  List<Json> emoji = [];
  @override
  List<Json>? segmentsOf(String text) => null;
}

/// The map with a place, visits, and nothing shared yet.
class _Map extends FakeSource {
  _Map(super.view);

  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async => switch (method) {
        'map_visits' => [
            {'start': 0, 'end': 5700000, 'place': null},
            {'start': 0, 'end': null, 'place': '[Home]'},
          ],
        _ => await super.call(method, params),
      };
}

Json _view({bool source = true, bool enabled = true, bool away = false}) => {
      ...enabledView(),
      'enabled': enabled,
      'source': source,
      'capture': away ? 'live' : 'background',
      'friends': <Json>[],
      'shares': <Json>[],
      'pick_words': {for (final k in ['open', 'section', 'nobody', 'search', 'empty']) k: '[$k]'},
      'sticker_words': {'here': '[Sticker here]'},
      if (away) 'trip': {'line': '[On my way to Ada] · [1.3 km as the crow flies] · [about 10 min]'},
      'places': [
        {'id': 'h', 'name': 'Studio', 'said': 'Studio', 'kind': 'custom', 'lat': 37.8, 'lon': -122.4}
      ],
      'footprint': {'cells': 12, 'area': '[0.4 km²]', 'squares': '[12 squares of about 1 ha explored]', 'around': '[4.7% of the area around you explored]'},
    };

void main() {
  final messenger = TestWidgetsFlutterBinding.ensureInitialized().defaultBinaryMessenger;
  const notify = MethodChannel('signal_guilds/notify');
  late Directory dir;
  late _Store store;

  setUpAll(() async {
    // The test font is twice as wide as what phones have.
    final roboto = FontLoader('Roboto');
    for (final weight in ['Regular', 'Medium', 'Bold']) {
      final bytes = File('${Platform.environment['FLUTTER_ROOT']}/bin/cache/artifacts/material_fonts/Roboto-$weight.ttf').readAsBytesSync();
      roboto.addFont(Future.value(ByteData.sublistView(bytes)));
    }
    await roboto.load();
  });
  setUp(() {
    dir = Directory.systemTemp.createTempSync('sg-map-words');
    messenger.setMockMethodCallHandler(notify, (_) async => null);
    Pure.startLanguage(dir.path, ['en-US']);
    AppLanguage.instance
      ..load(dir.path)
      ..choose('en-XA');
    store = _Store();
    setQuickReactionsFor(store, ['🔥', '👍', '❤️', '😂', '🙏', '🎉']);
  });
  tearDown(() {
    AppLanguage.instance.choose('en');
    messenger.setMockMethodCallHandler(notify, null);
    dir.deleteSync(recursive: true);
  });

  /// Whether [s] says anything that isn't core's: what's left of it without
  /// the phrases in brackets (one may have another in it) and [_theirs].
  String bare(String s) {
    for (var was = ''; was != s;) {
      was = s;
      s = s.replaceAll(RegExp(r'\[[^\[\]]*\]'), '');
    }
    for (final name in _theirs) {
      s = s.replaceAll(name, '');
    }
    return s.replaceAll(RegExp(r'[^\p{L}]', unicode: true), '');
  }

  /// Every word that's drawn, and every button's name, is core's, and whole.
  void core(WidgetTester t) {
    final all = t.renderObjectList<RenderParagraph>(find.byType(RichText)).toList();
    expect(all.where((p) => p.text.toPlainText().contains('[')), isNotEmpty);
    final hints = t.renderObjectList<RenderParagraph>(find.descendant(of: find.byType(InputDecorator), matching: find.byType(RichText))).toSet();
    final small = t.view.physicalSize.width < 700 && t.platformDispatcher.textScaleFactor == 2;
    for (final p in all) {
      final says = p.text.toPlainText();
      // An icon is a letter of its own font, and a face without a photo one
      // of a name's.
      if (says.characters.length == 1) continue;
      expect(bare(says), isEmpty, reason: says);
      // What a box says while it's empty may be cut on the smallest phone in
      // the largest letters.
      if (small && hints.contains(p)) continue;
      if (says.contains('[')) expect(p.didExceedMaxLines, isFalse, reason: 'cut: $says');
    }
    for (final tip in t.widgetList<Tooltip>(find.byType(Tooltip))) {
      expect(bare(tip.message ?? ''), isEmpty, reason: '${tip.message}');
    }
  }

  /// [name] on each phone at each text size: [draw]n, then [look]ed at. (An
  /// overflow fails the test by itself.)
  void each(String name, Widget Function() draw, Future<void> Function(WidgetTester t) look) {
    for (final size in const [Size(320, 568), Size(390, 844)]) {
      for (final scale in const [1.0, 2.0]) {
        testWidgets('$name, ${size.width.round()} wide, text at $scale', (t) async {
          t.view.devicePixelRatio = 2;
          t.view.physicalSize = size * 2;
          t.platformDispatcher.textScaleFactorTestValue = scale;
          addTearDown(t.view.reset);
          addTearDown(t.platformDispatcher.clearAllTestValues);
          await t.pumpWidget(MaterialApp(theme: buildTheme(), home: draw()));
          await t.pump();
          await t.pump(const Duration(seconds: 1));
          await look(t);
          expect(t.takeException(), isNull);
          await t.pumpWidget(const SizedBox());
          await t.pump(const Duration(seconds: 10));
        });
      }
    }
  }

  Future<void> press(WidgetTester t, Finder what, {bool long = false}) async {
    await t.ensureVisible(what.first);
    await t.pump();
    long ? await t.longPress(what.first) : await t.tap(what.first);
    await t.pump();
    await t.pump(const Duration(seconds: 1));
  }

  /// Down to the end, a screenful at a time, [look]ing at each.
  Future<void> down(WidgetTester t, void Function() look, {Finder? within}) async {
    final list = within ?? find.byType(Scrollable).last;
    for (var i = 0; i < 12; i++) {
      look();
      await t.drag(list, const Offset(0, -250), warnIfMissed: false);
      await t.pump(const Duration(seconds: 1));
    }
    look();
  }

  Finder key(String k) => find.byKey(ValueKey(k));

  group('stories:', () {
    each('the list', () => StoriesScreen(store: store), (t) async {
      core(t);
      await t.scrollUntilVisible(key('stories-hidden-toggle'), 100, scrollable: find.byType(Scrollable).first);
      await press(t, key('stories-hidden-toggle'));
      await down(t, () => core(t), within: find.byType(ListView));
      await press(t, key('story-row-Grace'), long: true);
      expect(find.text(Pure.chat('stories', 'unhide')), findsOneWidget);
      core(t);
    });

    each('the menu', () => StoriesScreen(store: store), (t) async {
      await press(t, key('stories-menu'));
      expect(find.text(Pure.chat('stories', 'turn_off')), findsOneWidget);
      core(t);
    });

    each('off', () {
      store.guild.on = false;
      return StoriesScreen(store: store);
    }, (t) async {
      core(t);
      // On the smallest phone in the largest letters it's further down.
      await t.ensureVisible(find.byKey(const ValueKey('stories-turn-on')));
      await t.pump();
      expect(find.text(Pure.chat('stories', 'turn_on')).hitTestable(), findsOneWidget);
    });

    each('a new one, which doesn’t go', () => StoryComposer(store: store), (t) async {
      core(t);
      // Typed on the story's own colour, in no box.
      final box = t.widget<InputDecorator>(find.byType(InputDecorator)).decoration;
      expect((box.filled, box.enabledBorder, box.focusedBorder), (false, InputBorder.none, InputBorder.none));
      // Whom it's for, as tall as its letters.
      final chip = t.getRect(find.byType(FilterChip)), word = t.getRect(find.descendant(of: find.byType(FilterChip), matching: find.byType(RichText)).first);
      expect(chip.top <= word.top && word.bottom <= chip.bottom, isTrue, reason: '$word in $chip');
      await t.enterText(key('story-compose-text'), 'sunrise');
      await t.pump();
      await press(t, key('story-send'));
      expect(find.text(Pure.chatLine('story_not_sent', {'why': '[It didn’t go.]'})), findsOneWidget);
      core(t);
    });

    each('someone’s, and a reply that doesn’t go', () => StoriesScreen(store: store), (t) async {
      await press(t, key('story-row-Ada'));
      expect(find.text(Pure.chatLine('story_replies', {'n': 3})), findsOneWidget);
      await t.enterText(key('story-reply-field'), 'sunrise');
      await t.pump(const Duration(milliseconds: 300));
      core(t);
      await press(t, key('story-reply-send'));
      expect(find.text(Pure.chatLine('story_not_replied', {'why': '[It didn’t go.]'})), findsOneWidget);
      core(t);
    });

    each('one of ours', () => StoriesScreen(store: store), (t) async {
      await press(t, key('my-story-0'));
      expect(find.text(Pure.chatLine('story_replies', {'n': 2})).hitTestable(), findsOneWidget);
      core(t);
      await press(t, key('story-views'));
      expect(find.text(Pure.chat('stories', 'views_off')), findsOneWidget);
      core(t);
    });
  });

  group('the map:', () {
    each('before it’s on', () => FriendMapScreen(source: _Map({..._view(enabled: false), 'intro': <Json>[]})), (t) async {
      expect(find.text(Pure.chat('map', 'turn_on')).hitTestable(), findsOneWidget);
      await down(t, () => core(t), within: find.byType(ListView));
    });

    each('on the way', () => FriendMapScreen(source: _Map(_view(away: true))), (t) async {
      expect(find.text(Pure.chat('map', 'end_trip')).hitTestable(), findsOneWidget);
      expect(find.text(Pure.chat('map', 'live')), findsOneWidget);
      core(t);
    });

    for (final here in [true, false]) {
      each(here ? 'whom it’s shared with' : 'shared from another device', () => FriendMapScreen(source: _Map(_view(source: here))), (t) async {
        await press(t, find.text(Pure.mapWord('sharing')));
        await down(t, () => core(t), within: find.byType(ListView).last);
        expect(find.text(Pure.chat('map', 'turn_off')).hitTestable(), findsOneWidget);
      });
    }

    each('a spot, and on the way there', () => FriendMapScreen(source: _Map(_view())), (t) async {
      await t.longPressAt(const Offset(160, 220));
      await t.pump(const Duration(seconds: 1));
      final go = find.text(Pure.chat('map', 'way_here'));
      for (final word in ['name_place', 'save', 'home', 'work']) {
        expect(find.text(Pure.chat('map', word)), findsOneWidget, reason: word);
      }
      core(t);
      await press(t, go);
      expect(find.text(Pure.mapWayTo(Pure.chat('map', 'a_spot'))), findsOneWidget);
      core(t);
      await t.ensureVisible(find.text(Pure.chat('map', 'start')));
    });

    for (final page in ['places', 'footprint']) {
      each('its $page', () => FriendMapScreen(source: _Map(_view()), open: 'friend-map-$page'), (t) async {
        await t.pump(const Duration(seconds: 1));
        if (page == 'places') {
          // Its name has the room it needs beside what's to press.
          final name = t.renderObject<RenderParagraph>(find.descendant(of: find.text('Studio'), matching: find.byType(RichText)));
          expect(name.size.height, lessThan(name.textScaler.scale(16) * 2), reason: 'on one line');
        }
        final last = find.text(Pure.chat('map', page == 'places' ? 'clear_visits' : 'clear_footprint'));
        await down(t, () => core(t), within: find.byType(Scrollable).last);
        expect(last.hitTestable(), findsOneWidget);
      });
    }
  });

  group('the location:', () {
    Widget asks({required bool oneGrant, required bool ios}) => Builder(
        builder: (ctx) => TextButton(
            onPressed: () => askForLocation(ctx, demo: true, ios: ios, state: () async => {'precise': false, 'coarse': false, 'background': oneGrant}, ask: (_) async => false), child: const Text('[go]')));

    each('the first question', () => asks(oneGrant: false, ios: false), (t) async {
      await press(t, find.text('[go]'));
      expect(find.text(Pure.chat('location', 'go_on')).hitTestable(), findsOneWidget);
      core(t);
    });

    for (final (oneGrant, ios) in [(true, false), (false, false), (false, true)]) {
      each('in the background${oneGrant ? ', on an old Android' : ''}${ios ? ', on an iPhone' : ''}', () => BackgroundLocationDisclosure(demo: true, ios: ios, oneGrant: oneGrant), (t) async {
        for (final choice in ['go_on', 'not_now']) {
          expect(find.text(Pure.chat('location', choice)).hitTestable(), findsOneWidget, reason: choice);
        }
        await down(t, () => core(t), within: find.byType(ListView));
      });
    }
  });
}
