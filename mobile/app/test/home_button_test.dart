// Home's button on the rail (home_button.dart) on core's own demo, whose
// Linus and Grace wait under Signal: their faces where core puts them, clear
// of the count; sigcord's icon with nobody waiting or with Home open; and a
// stranger's photo never asked for.
import 'dart:convert';
import 'dart:typed_data';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/dms.dart' show PersonAvatar;
import 'package:signal_guilds/home.dart' show ServerAndChannels;
import 'package:signal_guilds/home_button.dart';
import 'package:signal_guilds/native.dart' show Guild, NativeError;
import 'package:signal_guilds/notify.dart' show NativeNotify;
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/theme.dart';

import 'core_demo.dart';

class _Guild extends Fake implements Guild {
  _Guild(this.core);
  final CoreDemo core;

  @override
  Stream<Json> get changes => const Stream.empty();
  @override
  Future<dynamic> call(String method, [Json params = const {}]) async {
    try {
      return core.call(method, params);
    } on StateError catch (e) {
      throw NativeError(e.message);
    }
  }

  @override
  Future<dynamic> callApart(String method, [Json params = const {}]) => call(method, params);
  @override
  Future<Uint8List> bytes(String method, [Json params = const {}]) async => core.bytes(method, params);
}

/// Whose photos it was asked for.
class _Photos extends Fake implements GuildStore {
  final asked = <String>[];
  @override
  Future<Uint8List?> avatarOf(String aci) async {
    asked.add(aci);
    return null;
  }

  @override
  List<Json>? segmentsOf(String text) => null;
}

void main() {
  final icon = find.byKey(const ValueKey('home-icon'));
  Finder face(String aci) => find.byKey(ValueKey('home-face-$aci'));

  testWidgets('faces where core puts them, and the icon once Home is open', (tester) async {
    final core = CoreDemo.start();
    final store = GuildStore(_Guild(core), demo: true);
    // Or init waits for the phone's answer for good.
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(NativeNotify.ch, (c) async => null);
    await store.init();
    await tester.pumpWidget(MaterialApp(theme: buildTheme(), home: Scaffold(body: ServerAndChannels(store: store, onPicked: () {}))));
    await tester.pump(const Duration(milliseconds: 300));

    Json home() => store.servers.firstWhere((s) => s['id'] == 'home');
    final faces = ((home()['waiting'] as Json)['faces'] as List).cast<Json>();
    expect(faces.map((f) => f['name']), ['Linus', 'Grace']);
    final button = tester.getRect(find.byType(HomeButton));
    expect(button.size, const Size.square(HomeButton.side));
    for (final f in faces) {
      final {'x': num x, 'y': num y, 'size': num size} = f['spot'] as Json;
      final want = Rect.fromLTWH(button.left + x, button.top + y, size.toDouble(), size.toDouble());
      expect(tester.getRect(face(f['aci'] as String)), want.inflate(2), reason: '${f['name']}, and a ring');
    }
    expect(icon, findsNothing);
    // Both apps draw the newest over the rest.
    final drawn = tester.widgetList<PersonAvatar>(find.descendant(of: find.byType(HomeButton), matching: find.byType(PersonAvatar)));
    expect(drawn.map((a) => a.name), ['Grace', 'Linus']);
    final count = find.text((home()['badge'] as Map)['text'] as String).first;
    final badge = tester.getRect(find.ancestor(of: count, matching: find.byType(Container)).first);
    expect(badge.contains(tester.getCenter(face(faces.first['aci'] as String))), isFalse);
    expect(badge.overlaps(button), isTrue, reason: 'it is the count on this button');

    await store.selectServer('home');
    await tester.pump(const Duration(milliseconds: 300));
    expect(icon, findsOneWidget);
    expect(find.descendant(of: find.byType(HomeButton), matching: find.byType(PersonAvatar)), findsNothing);

    await tester.pumpWidget(const SizedBox());
    store.notifier.stop();
    store.dispose();
    core.stop();
    await tester.pump(const Duration(minutes: 1));
  });

  testWidgets('one alone is the button, and a stranger only initials', (tester) async {
    final store = _Photos();
    const ada = '00000000-0000-4000-8000-000000000001', rin = '00000000-0000-4000-8000-000000000002';
    Json one(String aci, String name, bool photo) =>
        {'aci': aci, 'name': name, 'me': false, 'photo': photo, 'spot': {'x': 0.0, 'y': 0.0, 'size': 48.0}};
    // As it comes over the FFI: whole numbers may be ints.
    Json home(List<Json> faces) => jsonDecode(jsonEncode({'id': 'home', 'name': 'Signal', 'waiting': {'faces': faces, 'more': false}})) as Json;
    Future<void> show(Json h) => tester.pumpWidget(MaterialApp(home: Center(child: HomeButton(store: store, home: h, selected: false))));

    await show(home([one(rin, 'Rin', false)]));
    expect(tester.getRect(face(rin)), tester.getRect(find.byType(HomeButton)));
    expect(find.text('R'), findsOneWidget);
    expect(tester.widget<CircleAvatar>(find.byType(CircleAvatar)).backgroundColor, avatarColor(rin), reason: 'their own colour still');
    expect(store.asked, isEmpty);
    await show(home([one(ada, 'Ada', true)]));
    expect(store.asked, [ada]);

    // Core's fourth and fifth are for the computer's.
    await show(home([one(ada, 'Ada', true), {...one(rin, 'Rin', true), 'spot': null}]));
    expect(face(rin), findsNothing);
    expect(tester.getRect(face(ada)), tester.getRect(find.byType(HomeButton)));

    await show(home([]));
    expect(icon, findsOneWidget);
    await show({'id': 'home', 'name': 'Signal'});
    expect(icon, findsOneWidget, reason: 'a test’s, or an older core’s');
  });
}
