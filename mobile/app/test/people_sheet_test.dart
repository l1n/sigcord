// Who reacted (people_sheet.dart; DESIGN.md, Who reacted): each row is a
// person, whose photo is asked for by their id, not their name; two people
// with one name are two rows; the strip switches emoji; ours can be taken
// back; the sheet follows the message while it's open.
import 'dart:typed_data';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/dms.dart' show PersonAvatar;
import 'package:signal_guilds/people_sheet.dart';
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/theme.dart';

final _a = 'a' * 36, _b = 'b' * 36, _me = 'c' * 36;

class _Store extends ChangeNotifier implements GuildStore {
  @override
  List<Json> messages = [];
  final photos = <String>[];
  final reacted = <(Json, bool, bool)>[];
  @override
  List<Json>? segmentsOf(String text) => null;
  @override
  Future<Uint8List?> avatarOf(String aci) async {
    photos.add(aci);
    return null;
  }

  @override
  Future<void> react(Json msg, Json emoji, bool add, {bool burst = false}) async => reacted.add((emoji, add, burst));
  void changed() => notifyListeners();
  @override
  dynamic noSuchMethod(Invocation i) => super.noSuchMethod(i);
}

Json _p(String aci, String name) => {'aci': aci, 'name': name, 'me': aci == _me};
Json _chip(String e, List<Json> people, [List<Json> burst = const []]) => {
      'emoji': {'t': 'unicode', 'v': e},
      'label': e,
      'custom': null,
      'twemoji': const <String>[],
      'fallback': e,
      'count': people.length + burst.length,
      'me': false,
      'users': [for (final p in people) p['name']],
      'people': people,
      'burst_people': burst,
    };
Json _msg(List<Json> reactions) => {
      'group': 'g',
      'author': _a,
      'sent_at': 5,
      'reactions': reactions,
      'actions': {'can_react': true},
    };

Future<void> _open(WidgetTester tester, _Store store, Json msg, Json r) async {
  await tester.pumpWidget(MaterialApp(
    theme: buildTheme(),
    home: Builder(builder: (context) => TextButton(onPressed: () => showReactors(context, store, msg, r), child: const Text('open'))),
  ));
  await tester.tap(find.text('open'));
  await tester.pumpAndSettle();
}

Finder _tab(String label) => find.byKey(ValueKey('people-tab-$label'));

void main() {
  testWidgets('each row asks for its person’s photo, and one name can be two people', (tester) async {
    final store = _Store();
    final fire = _chip('🔥', [_p(_a, 'Sam')], [_p(_b, 'Sam')]);
    final msg = _msg([fire, _chip('👀', [_p(_me, 'You')])]);
    store.messages = [msg];
    await _open(tester, store, msg, fire);
    // Open on the one held, super reactions first.
    expect(find.widgetWithText(ListTile, 'Sam'), findsNWidgets(2));
    expect(tester.widgetList<PersonAvatar>(find.byType(PersonAvatar)).map((a) => a.seed), [_b, _a]);
    expect(store.photos.toSet(), {_a, _b});
    expect(find.text('You'), findsNothing);
    await tester.tap(_tab('All'));
    await tester.pumpAndSettle();
    expect(find.byType(ListTile), findsNWidgets(3));
    expect(find.bySemanticsLabel('🔥, 2 reactions'), findsOneWidget);
  });

  testWidgets('under All each person is there once, with every emoji they gave', (tester) async {
    final store = _Store();
    final fire = _chip('🔥', [_p(_a, 'Ada'), _p(_me, 'You')]);
    final msg = _msg([fire, _chip('👀', [_p(_a, 'Ada'), _p(_me, 'You')])]);
    store.messages = [msg];
    await _open(tester, store, msg, fire);
    expect(find.byKey(const ValueKey('remove-reaction-0')), findsOneWidget);
    await tester.tap(_tab('All'));
    await tester.pumpAndSettle();
    expect(find.byType(ListTile), findsNWidgets(2));
    expect(find.descendant(of: find.byKey(ValueKey('person-$_a')), matching: find.byType(ReactionGlyph)), findsNWidgets(2));
    // Which of ours to take back isn't clear here: on its own tab it is.
    expect(find.text('Remove'), findsNothing);
    await tester.tap(_tab('👀'));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('remove-reaction-1')));
    expect(store.reacted.single.$1['v'], '👀');
  });

  testWidgets('ours is taken back from its row, and the sheet follows the message', (tester) async {
    final store = _Store();
    final fire = _chip('🔥', [_p(_a, 'Ada'), _p(_me, 'You')]);
    final msg = _msg([fire]);
    store.messages = [msg];
    await _open(tester, store, msg, fire);
    // One emoji: no strip.
    expect(find.byKey(const ValueKey('people-tabs')), findsNothing);
    await tester.tap(find.byKey(const ValueKey('remove-reaction-0')));
    expect(store.reacted.single.$2, false);
    expect(store.reacted.single.$1['v'], '🔥');
    store.messages = [
      _msg([_chip('🔥', [_p(_a, 'Ada')]), _chip('👀', [_p(_b, 'Bo')])])
    ];
    store.changed();
    await tester.pumpAndSettle();
    expect(find.text('You'), findsNothing);
    expect(_tab('👀'), findsOneWidget);
  });
}
