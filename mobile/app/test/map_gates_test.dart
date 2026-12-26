// Our rules by place and by closeness (lib/map_gates.dart), in core's words.

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/map_gates.dart';
import 'package:signal_guilds/map_play/seen_as.dart';

import 'friend_map_test.dart' show FakeSource, enabledView;

List<Map<String, dynamic>> choices(String chosen, {bool usual = false}) => [
      if (usual) {'id': 'usual', 'label': 'Usual: as shared', 'chosen': chosen == 'usual'},
      for (final (id, label) in [('off', 'As shared'), ('approximate', 'Roughly'), ('nothing', 'Nothing')]) {'id': id, 'label': label, 'chosen': id == chosen},
    ];

Map<String, dynamic> gates({String show = 'off', List<Map<String, dynamic>> close = const []}) => {
      'title': 'Protected areas and close friends', 'intro': 'Told to no one.', 'close_title': 'Close friends', 'close_note': 'They see it all.', //
      'close_add': 'Choose close friends…', 'close_nobody': 'Nobody yet.', 'close': close,
      'areas_title': 'Protected areas', 'areas_note': 'While you’re there.', 'areas_empty': 'Save a place first.', 'size_label': 'Size',
      'areas': [
        {
          'id': show == 'off' ? null : 'a1', 'place': 'p1', 'name': 'Home', 'kind': 'home', 'lat': 37.8, 'lon': -122.4, 'radius_m': 100, 'show': show, 'choices': choices(show), //
          'sizes': [
            if (show != 'off')
              for (final m in [100, 400]) {'radius_m': m, 'label': '$m m', 'chosen': m == 100},
          ],
        },
      ],
      'city': {'label': 'In another city', 'note': 'Within about 30 km.', 'choices': choices('off')},
      'city_for': 'For everyone who isn’t a close friend', 'note': null,
    };

class GatesSource extends FakeSource {
  GatesSource(super.view);
  Map<String, dynamic>? ask;
  bool close = false;
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    final r = await super.call(method, params);
    final rules = (params['share'] as Map?)?['rules'] as Map?;
    return switch (method) {
      'map_trip_ask' => ask,
      'map_person_rules' => {
          'shown': true, 'close': {'label': 'Close friend', 'note': 'Not told.', 'on': rules?['close'] ?? close}, //
          'city': {'label': 'In another city', 'note': 'Within about 30 km.', 'choices': choices(rules?['city'] as String? ?? 'usual', usual: true)},
          'city_shown': true, 'now': (rules?['close'] ?? close) == true ? null : 'Only roughly for now: you’re in a protected area',
        },
      _ => r,
    };
  }

  List<Map<String, dynamic>> of(String m) => [for (final (n, p) in calls) if (n == m) p];
}

void main() {
  void tall(WidgetTester t) {
    t.view.physicalSize = const Size(1080, 2800);
    t.view.devicePixelRatio = 2.5;
    addTearDown(t.view.reset);
  }

  for (final scale in [1.0, 2.0]) {
    testWidgets('the page: a place, its size, the city, a close friend, text at $scale', (t) async {
      tall(t);
      t.platformDispatcher.textScaleFactorTestValue = scale;
      addTearDown(t.platformDispatcher.clearTextScaleFactorTestValue);
      final src = GatesSource({...enabledView(), 'gates': gates()})..people = [{'aci': 'ada', 'name': 'Ada'}];
      await t.pumpWidget(MaterialApp(home: GatesScreen(source: src)));
      await t.pumpAndSettle();
      Future<void> tap(Finder f) async {
        await t.scrollUntilVisible(f, 200, scrollable: find.byType(Scrollable).first);
        await t.tap(f);
        await t.pumpAndSettle();
      }

      expect(find.text('Nobody yet.'), findsOneWidget);
      expect(find.byKey(const ValueKey('map-area-0-size-400')), findsNothing, reason: 'no size until it is protected');
      src.view = {...src.view, 'gates': gates(show: 'nothing')};
      await tap(find.byKey(const ValueKey('map-area-0-nothing')));
      expect(src.of('map_area').single, {'spot': {'place': 'p1'}, 'show': 'nothing'});
      await tap(find.byKey(const ValueKey('map-area-0-size-400')));
      expect(src.of('map_area').last, {'spot': {'area': 'a1'}, 'show': 'nothing', 'radius_m': 400});
      await tap(find.byKey(const ValueKey('map-city-approximate')));
      expect(src.of('map_city').single, {'show': 'approximate'});
      await t.drag(find.byType(ListView), const Offset(0, 3000));
      await t.pumpAndSettle();
      await tap(find.byKey(const ValueKey('map-close-add')));
      await t.tap(find.text('Ada'));
      await t.pumpAndSettle();
      expect(src.of('map_tick').first['for'], 'close');
      expect(src.of('map_close').single, {'aci': 'ada', 'on': true});
      await t.pumpWidget(const SizedBox());
    });
  }

  Future<List<Map<String, dynamic>>> editor(WidgetTester t, GatesSource src, Map<String, dynamic> share) async {
    tall(t);
    final saved = <Map<String, dynamic>>[];
    await t.pumpWidget(MaterialApp(
        home: Scaffold(
            body: ShareChooser(
                src: src,
                person: const {'aci': 'ada', 'name': 'Ada'},
                share: share,
                me: const [37.8, -122.4],
                face: (_, __, size) => SizedBox.square(dimension: size),
                save: (s) async {
                  saved.add(s);
                  return false;
                }))));
    await t.pumpAndSettle();
    return saved;
  }

  testWidgets('the share editor: what a rule makes of it, kept only with Save', (t) async {
    final src = GatesSource(enabledView());
    final saved = await editor(t, src, {'mode': 'precise'});
    final now = find.byKey(const ValueKey('share-rule-now')), close = find.byKey(const ValueKey('share-close'));
    expect(now, findsOneWidget);
    expect(src.of('map_seen_as').single['share'], isNot(contains('rules')), reason: 'untouched, those in force hold');
    await t.ensureVisible(close);
    await t.tap(close);
    await t.pumpAndSettle();
    expect(now, findsNothing);
    expect((src.of('map_seen_as').last['share'] as Map)['rules'], {'close': true, 'city': 'usual'}, reason: 'the preview has them too');
    expect(saved, isEmpty);
    await t.tap(find.byKey(const ValueKey('share-save')));
    await t.pumpAndSettle();
    expect(saved.single['rules'], {'close': true, 'city': 'usual'});
  });

  testWidgets('a close friend we don’t share with yet can be one no longer', (t) async {
    final src = GatesSource(enabledView())..close = true;
    final saved = await editor(t, src, {'mode': 'off'});
    await t.tap(find.byKey(const ValueKey('share-precise')));
    await t.pumpAndSettle();
    final close = find.byKey(const ValueKey('share-close'));
    await t.ensureVisible(close);
    await t.tap(close);
    await t.pumpAndSettle();
    await t.tap(find.byKey(const ValueKey('share-save')));
    await t.pumpAndSettle();
    expect(saved.single['rules'], {'close': false, 'city': 'usual'});
  });

  testWidgets('before a trip: asked only when a rule would hide part of it', (t) async {
    final src = GatesSource(enabledView());
    late BuildContext context;
    await t.pumpWidget(MaterialApp(home: Builder(builder: (c) {
      context = c;
      return const SizedBox();
    })));
    expect(await askTripRules(context, src, {'kind': 'friend', 'aci': 'ada'}, {'ada'}), false);
    src.ask = {'title': 'Show Ada the whole way?', 'text': 'Less of it.', 'keep': 'Keep to my rules', 'open': 'Show the whole way', 'cancel': 'Cancel'};
    for (final (word, want) in [('Keep to my rules', false), ('Show the whole way', true), ('Cancel', null)]) {
      bool? got = !(want ?? false);
      unawaited(askTripRules(context, src, {'kind': 'friend', 'aci': 'ada'}, {'ada'}).then((v) => got = v));
      await t.pumpAndSettle();
      await t.tap(find.text(word));
      await t.pumpAndSettle();
      expect(got, want);
    }
  });
}
