// Notification profiles (notify_profiles.dart) on core's own demo: one made,
// filled and given its hours on its page, one turned on from the sheet, the
// sign that says so, and one of Signal's, shown and not to be changed.
import 'dart:async';
import 'dart:typed_data';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/emoji.dart' show EmojiGlyph;
import 'package:signal_guilds/native.dart' show Guild, NativeError;
import 'package:signal_guilds/notify_profiles.dart';
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/theme.dart';

import 'core_demo.dart';

class _Guild extends Fake implements Guild {
  _Guild(this.core);
  final CoreDemo core;
  final _changes = StreamController<Json>.broadcast();

  @override
  Stream<Json> get changes => _changes.stream;

  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    final Object? out;
    try {
      out = core.call(method, params);
    } on StateError catch (e) {
      throw NativeError(e.message.split(': ').skip(1).join(': '));
    }
    // As core says it.
    if (method == 'change_notify_profile') _changes.add({'type': 'notify_profiles'});
    return out;
  }
}

class _Store extends Fake implements GuildStore {
  _Store(CoreDemo core)
      : guild = _Guild(core),
        servers = (core.call('servers') as List).cast<Json>();
  @override
  final List<Json> servers;
  final notices = <String>[];

  @override
  final _Guild guild;
  @override
  late final NotifyProfiles notifyProfiles = NotifyProfiles(guild.call, guild.changes, say: notices.add);
  @override
  List<Json>? segmentsOf(String text) => null;
  @override
  Future<Uint8List?> avatarOf(String aci) async => null;
}

void main() {
  late CoreDemo core;
  late _Store store;

  setUp(() {
    core = CoreDemo.start();
    store = _Store(core);
  });
  tearDown(() => core.stop());

  Json row(String name) => ((core.call('notify_profiles') as Json)['rows'] as List).cast<Json>().firstWhere((r) => r['name'] == name);
  Json page(String name) => core.call('notify_profile', {'id': row(name)['id']}) as Json;
  String? on() => (core.call('notify_profile_on') as Json?)?['name'] as String?;
  Finder key(String k) => find.byKey(ValueKey(k));

  Future<void> show(WidgetTester tester, Widget Function(BuildContext) body) async {
    tester.view.physicalSize = const Size(400, 1600);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(MaterialApp(theme: buildTheme(), home: Scaffold(body: Builder(builder: body))));
    await tester.pumpAndSettle();
  }

  Future<void> tap(WidgetTester tester, Finder f) async {
    await tester.tap(f);
    await tester.pumpAndSettle();
  }

  testWidgets('one is made, filled, and given its hours', (tester) async {
    await show(tester, (context) => TextButton(onPressed: () => showNotifyProfilesPage(context, store), child: const Text('go')));
    await tap(tester, find.text('go'));
    await tap(tester, key('profile-new'));
    // No name: core says why, and it stays open.
    await tap(tester, key('profile-save'));
    expect(tester.widget<TextField>(key('profile-name')).decoration!.errorText, isNotEmpty);
    await tap(tester, key('profile-suggested-Work'));
    expect(tester.widget<TextField>(key('profile-name')).decoration!.errorText, isNull);
    await tap(tester, key('profile-save'));
    expect(((page('Work')['allowed'] as List).length, row('Work')['emoji'], on()), (0, '💪', null));

    // On to its page, as in Signal: who's allowed.
    await tap(tester, key('profile-allow'));
    await tester.enterText(key('profile-search'), 'book club');
    await tester.pump(const Duration(milliseconds: 200));
    await tester.pumpAndSettle();
    await tap(tester, key('place-Book Club'));
    await tester.enterText(key('profile-search'), 'night owls');
    await tester.pump(const Duration(milliseconds: 200));
    await tester.pumpAndSettle();
    expect(find.descendant(of: key('place-Night Owls'), matching: find.byType(EmojiGlyph)), findsOneWidget, reason: 'its icon on the rail');
    await tester.enterText(key('profile-search'), 'book club');
    await tester.pump(const Duration(milliseconds: 200));
    expect(key('place-Night Owls'), findsOneWidget, reason: 'the last list, until the next is there');
    await tester.pumpAndSettle();
    expect(key('place-Night Owls'), findsNothing);
    expect(((page('Work')['allowed'] as List).single as Json)['on'], true);
    expect(find.byIcon(Icons.check_circle_rounded), findsOneWidget, reason: 'and it says so at once');
    await tester.enterText(key('profile-search'), 'zzzz');
    await tester.pump(const Duration(milliseconds: 200));
    await tester.pumpAndSettle();
    expect(find.text('No results found'), findsOneWidget);
    await tester.pageBack();
    await tester.pumpAndSettle();
    expect(key('allowed-Book Club'), findsOneWidget);

    final calls = (page('Work')['calls'] as Json)['on'];
    await tap(tester, key('profile-calls'));
    expect((page('Work')['calls'] as Json)['on'], calls != true);

    expect(key('profile-start'), findsNothing);
    await tap(tester, key('profile-automatic'));
    final days = ((page('Work')['times'] as Json)['schedule'] as Json)['days'] as int;
    await tap(tester, key('profile-day-Sun'));
    expect(((page('Work')['times'] as Json)['schedule'] as Json)['days'], days ^ 1);
    // The clock, typed: 18:30.
    await tap(tester, key('profile-end'));
    await tap(tester, find.byIcon(Icons.keyboard_outlined));
    await tester.enterText(find.byType(EditableText).first, '6');
    await tester.enterText(find.byType(EditableText).last, '30');
    await tap(tester, find.text('PM'));
    await tap(tester, find.text('OK'));
    final s = (page('Work')['times'] as Json)['schedule'] as Json;
    expect((s['end'], s['on']), (18 * 60 + 30, true));
    expect(find.text((((page('Work')['times'] as Json)['end']) as Json)['text'] as String), findsOneWidget);

    await tester.ensureVisible(key('profile-delete'));
    await tap(tester, key('profile-delete'));
    await tap(tester, key('profile-delete-ok'));
    expect(key('profile-row-Work'), findsNothing);
    expect(key('profile-row-Sleep'), findsOneWidget, reason: 'back on the list, with Signal’s');
    expect(store.notices, isEmpty);
  });

  testWidgets('the sheet turns one on, and the sign says which', (tester) async {
    core.call('change_notify_profile', {
      'op': {'op': 'look', 'name': 'Work', 'emoji': '💪'}
    });
    await show(tester, (_) => NotifyProfileSign(store: store));
    await tester.runAsync(store.notifyProfiles.load);
    await tester.pumpAndSettle();
    expect(key('profile-sign'), findsNothing);
    unawaited(showNotifyProfiles(tester.element(find.byType(Scaffold)), store));
    await tester.pumpAndSettle();
    await tap(tester, key('profile-Work'));
    expect(on(), 'Work');
    // The other, for an hour: Work gives way.
    await tap(tester, key('profile-times-Sleep'));
    await tap(tester, find.text('For 1 hour'));
    expect(on(), 'Sleep');
    expect(find.text('For 1 hour'), findsNothing);
    await tester.tapAt(const Offset(10, 10));
    await tester.pumpAndSettle();
    expect(tester.widget<IconButton>(key('profile-sign')).tooltip, contains('Sleep'));
    // The sign leads back to it, to turn it off.
    await tap(tester, key('profile-sign'));
    await tap(tester, key('profile-Sleep'));
    expect(on(), isNull);
    expect(key('profile-sign'), findsNothing);
    // To one's page.
    await tap(tester, key('profile-times-Work'));
    await tap(tester, find.text('View settings'));
    expect(key('profile-allow'), findsOneWidget);
  });

  testWidgets('one of Signal’s is shown, and only turned on and off', (tester) async {
    await show(tester, (_) => NotifyProfilePage(store: store, id: row('Sleep')['id'] as String));
    expect(key('allowed-Family'), findsOneWidget);
    expect(find.text('From Signal · Off'), findsOneWidget);
    for (final no in ['profile-edit', 'profile-allow', 'profile-delete']) {
      expect(key(no), findsNothing, reason: no);
    }
    expect(find.byIcon(Icons.remove_circle_outline_rounded), findsNothing);
    expect(tester.widget<SwitchListTile>(key('profile-calls')).onChanged, isNull);
    await tap(tester, key('profile-on'));
    expect(on(), 'Sleep');
  });
}
