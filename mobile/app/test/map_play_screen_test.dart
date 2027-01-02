// The playful half where it stands on the map (friend_map.dart's slots):
// thrown from a friend's card, stories from their ring, what they ask, and
// where a notification takes us. The pieces alone: map_play_test.dart.

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/friend_map.dart';
import 'package:signal_guilds/map_host.dart' show MapHost;
import 'package:signal_guilds/map_play/map_story.dart';
import 'package:signal_guilds/map_play/on_map.dart' show openShareChooser;
import 'package:signal_guilds/map_play/seen_as.dart';
import 'package:signal_guilds/native.dart' show NativeError;

import 'friend_map_test.dart' show FakeSource, enabledView;
import 'map_play_test.dart' as play;

Map<String, dynamic> ada({Map<String, dynamic> more = const {}}) => {
      'aci': 'ada', 'name': 'Ada', 'mode': 'precise', 'lat': 37.8040, 'lon': -122.4460, 'acc': 8, 'at': 0, 'live': false, 'stale': false, //
      'facts': [], 'look': {'doing': play.forLong('Walking', ' for 12 min'), 'near': '1 km away', 'line': '1 km away'},
      'status': {'icon': 'walking', 'line': 'Walking', 'full': play.forLong('Walking', ' for 12 min')},
      'story': {'count': 2, 'unseen': 1},
      'play': {'buzz': true, 'burst': true, 'ask_hang': true, 'ask_location': false, 'muted': false},
      ...more,
    };

Map<String, dynamic> lively() => {
      ...enabledView(),
      'friends': [ada()],
      'burst_rules': {...play.rules, 'mute': 'Mute Ada', 'unmute': 'Unmute Ada'},
      'stories': [
        {'aci': null, 'name': 'You', 'count': 1, 'unseen': 0},
        {'aci': 'ada', 'name': 'Ada', 'count': 2, 'unseen': 1},
      ],
      'play_words': {'hang': 'Hang out?', 'seen_as': 'How they see you', 'save': 'Save'},
    };

class LivelySource extends FakeSource {
  LivelySource(super.view);

  /// Core's refusal of an ask.
  String? refuse;
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    final r = await super.call(method, params);
    return switch (method) {
      'map_burst' => {'id': 1, 'count': 1, 'counter': '×1', 'full': false},
      'map_ask' => refuse == null ? 'Asked Ada' : throw NativeError(refuse!),
      'map_story' => {
          'aci': params['aci'], 'name': 'Ada', 'title': 'Ada’s last 24 hours', 'empty': null, 'note': '', //
          'items': [play.moment('1', 'At home')],
        },
      'map_seen_as' => {'aci': 'ada', 'name': 'Ada', 'title': 'How Ada sees you', 'line': 'Ada sees nothing.', 'pin': null, 'story': null},
      _ => r,
    };
  }

  List<Map<String, dynamic>> of(String m) => [for (final (n, p) in calls) if (n == m) p];
}

/// Time enough for whatever flies or slides; the map never quite settles.
Future<void> pass(WidgetTester tester, [int ms = 900]) async {
  for (var t = 0; t < ms; t += 50) {
    await tester.pump(const Duration(milliseconds: 50));
  }
}

Future<LivelySource> open(WidgetTester tester, {Map<String, dynamic>? view}) async {
  tester.view.physicalSize = const Size(1080, 2200);
  tester.view.devicePixelRatio = 2.5;
  addTearDown(tester.view.reset);
  final src = LivelySource(view ?? lively());
  await tester.pumpWidget(MaterialApp(home: FriendMapScreen(source: src)));
  await pass(tester);
  return src;
}

Future<void> done(WidgetTester tester) async {
  await tester.pumpWidget(const SizedBox());
  await tester.pump(const Duration(seconds: 7));
}

void main() {
  final pin = find.byKey(const ValueKey('map-pin-ada'));

  testWidgets('a favourite on the card is thrown at their pin', (tester) async {
    final src = await open(tester);
    await tester.tap(pin);
    await pass(tester);
    expect(find.textContaining('Walking', findRichText: true), findsWidgets, reason: 'what she is doing, on her card');
    expect(find.byKey(const ValueKey('map-action-buzz')), findsNothing, reason: 'it is on the wheel');
    await tester.tap(find.byKey(const ValueKey('throw-0')));
    await tester.pump(const Duration(milliseconds: 50));
    expect(src.of('map_burst').single['aci'], 'ada');
    await pass(tester);
    await done(tester);
  });

  testWidgets('a pin opens the card, and the open one its story', (tester) async {
    await open(tester);
    await tester.tap(pin);
    await pass(tester);
    expect(find.byKey(const ValueKey('map-card-ada')), findsOneWidget);
    expect(find.byType(MapStoryScreen), findsNothing);
    await tester.tap(pin);
    await pass(tester);
    expect(find.byType(MapStoryScreen), findsOneWidget);
    expect(find.text('At home'), findsOneWidget);
    await done(tester);
  });

  testWidgets('an ask core won’t send again yet says why, in its words', (tester) async {
    final src = await open(tester);
    await tester.tap(pin);
    await pass(tester);
    await tester.tap(find.byKey(const ValueKey('map-card-more')));
    await pass(tester);
    final hang = find.byKey(const ValueKey('map-action-ask_hang'));
    await tester.tap(hang);
    await pass(tester);
    expect(find.text('Asked Ada'), findsOneWidget);
    const why = 'you’ve asked them lately: give it three hours';
    src.refuse = why;
    await tester.tap(hang);
    await pass(tester);
    expect(src.of('map_ask').length, 2);
    expect(find.text(why), findsOneWidget);
    expect(hang, findsOneWidget, reason: 'it can be asked again later');
    await done(tester);
  });

  // A row that's too tall for it is an overflow, which fails this.
  for (final scale in [0.85, 1.0, 1.15, 1.35, 2.0, 3.12]) {
    testWidgets('the strip is as tall as what stands in it, with text at $scale', (tester) async {
      tester.platformDispatcher.textScaleFactorTestValue = scale;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      final src = await open(tester);
      final strip = find.ancestor(of: find.byKey(const ValueKey('map-strip-ada')), matching: find.byType(ListView)).first;
      for (final t in tester.widgetList<Text>(find.descendant(of: find.byKey(const ValueKey('map-strip-ada')), matching: find.byType(Text)))) {
        expect(tester.getBottomLeft(find.byWidget(t)).dy, lessThanOrEqualTo(tester.getBottomLeft(strip).dy), reason: t.data);
      }
      expect(src.of('map_view'), isNotEmpty);
      await tester.pumpWidget(const SizedBox());
    });
  }

  testWidgets('our own story is in the strip', (tester) async {
    final src = await open(tester);
    await tester.tap(find.byKey(const ValueKey('map-story-mine')));
    await pass(tester);
    expect(find.byType(MapStoryScreen), findsOneWidget);
    expect(src.of('map_story').first['aci'], null);
    await done(tester);
  });

  testWidgets('asking goes to core and its answer is said; no word, no button', (tester) async {
    final src = await open(tester);
    await tester.tap(pin);
    await pass(tester);
    await tester.tap(find.byKey(const ValueKey('map-card-more')));
    await pass(tester);
    await tester.tap(find.byKey(const ValueKey('map-action-ask_hang')));
    await pass(tester, 200);
    expect(src.of('map_ask').single, {'aci': 'ada', 'kind': 'hang'});
    expect(find.text('Asked Ada'), findsOneWidget);
    src.view = {...src.view, 'play_words': null};
    await pass(tester, 2200);
    expect(find.byKey(const ValueKey('map-action-ask_hang')), findsNothing);
    await done(tester);
  });

  testWidgets('what they ask is a card, not also a banner, and the map under it still answers', (tester) async {
    final src = await open(tester);
    src.view = {
      ...src.view,
      'asks': [play.ask]
    };
    src.controller.add({'type': 'map', 'event': 'ask', 'from': 'ada', 'kind': 'hang', 'title': 'Ada wants to hang out', 'body': 'x'});
    await pass(tester);
    expect(find.text('Ada wants to hang out'), findsOneWidget);
    expect(find.textContaining(' · x'), findsNothing);
    await tester.tap(pin);
    await pass(tester);
    expect(find.byKey(const ValueKey('map-card-ada')), findsOneWidget);
    await done(tester);
  });

  testWidgets('their page: how they see us, and quiet', (tester) async {
    final src = await open(tester);
    await tester.tap(pin);
    await pass(tester);
    await tester.tap(find.byKey(const ValueKey('map-card-more')));
    await pass(tester);
    await tester.tap(find.byKey(const ValueKey('map-card-page')));
    await pass(tester);
    await tester.tap(find.byKey(const ValueKey('map-more-mute')));
    await pass(tester);
    expect(src.of('map_mute').single, {'aci': 'ada', 'on': true});
    await tester.tap(find.byKey(const ValueKey('map-card-page')));
    await pass(tester);
    await tester.tap(find.byKey(const ValueKey('map-more-seen-as')));
    await pass(tester);
    expect(find.byType(SeenAsScreen), findsOneWidget);
    expect(find.text('Ada sees nothing.'), findsOneWidget);
    await done(tester);
  });

  testWidgets('a notification takes the open map to a friend, or to sharing', (tester) async {
    await open(tester);
    await tester.tap(find.byKey(const ValueKey('map-story-mine')));
    await pass(tester);
    FriendMapHub.goTo!({'aci': 'ada'}, false);
    await pass(tester);
    expect(find.byType(MapStoryScreen), findsNothing);
    expect(find.byKey(const ValueKey('map-card-ada')), findsOneWidget);
    FriendMapHub.goTo!({'aci': 'ada', 'name': ''}, true);
    await pass(tester);
    expect(find.byType(ShareChooser), findsOneWidget);
    await done(tester);
    expect(FriendMapHub.goTo, null);
  });

  group('choosing what a friend sees', () {
    late List<String> order;
    late bool allowed;

    Future<LivelySource> choose(WidgetTester tester, {required String mode}) async {
      order = [];
      allowed = true;
      final src = await open(tester, view: {
        ...lively(),
        'shares': [
          {'aci': 'ada', 'name': 'Ada', 'mode': mode, 'until': null, 'on': mode != 'off'}
        ],
      });
      final host = tester.state(find.byType(FriendMapScreen)) as MapHost;
      unawaited(openShareChooser(host, {'aci': 'ada', 'name': 'Ada'}, first: () async {
        order.add('asked');
        return allowed;
      }));
      await pass(tester);
      return src;
    }

    Finder save() => find.byKey(const ValueKey('share-save'));

    testWidgets('stopping is one tap, at once', (tester) async {
      final src = await choose(tester, mode: 'precise');
      await tester.ensureVisible(find.byKey(const ValueKey('share-stop')));
      await tester.tap(find.byKey(const ValueKey('share-stop')));
      await pass(tester);
      expect(src.of('map_share').single['mode'], 'off');
      expect(order, isEmpty);
      expect(find.byType(ShareChooser), findsNothing);
      await done(tester);
    });

    testWidgets('a first share asks for the location once Save is pressed, not before', (tester) async {
      final src = await choose(tester, mode: 'off');
      await tester.tap(find.byKey(const ValueKey('share-ghost')));
      await pass(tester);
      expect(save().hitTestable(), findsOneWidget, reason: 'in sight without scrolling');
      expect(order, isEmpty);
      allowed = false;
      await tester.tap(save());
      await pass(tester);
      expect(order, ['asked']);
      expect(src.of('map_share'), isEmpty, reason: 'refused: nothing shared, the choice still there');
      expect(find.byType(ShareChooser), findsOneWidget);
      allowed = true;
      await tester.tap(save());
      await pass(tester);
      expect(src.of('map_share').single['mode'], 'ghost');
      await done(tester);
    });

    testWidgets('left without Save, nothing is kept', (tester) async {
      final src = await choose(tester, mode: 'precise');
      await tester.tap(find.byKey(const ValueKey('share-ghost')));
      await pass(tester);
      await tester.binding.handlePopRoute();
      await pass(tester);
      expect(find.byType(ShareChooser), findsNothing);
      expect(src.of('map_share'), isEmpty);
      await done(tester);
    });
  });
}
