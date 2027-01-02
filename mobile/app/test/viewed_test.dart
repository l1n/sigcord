// Viewed receipts (viewed.dart; DESIGN.md, Viewed receipts): the mark under
// ours ("Played", "Viewed by Ada and Bo", a tap listing everyone), and
// playing someone's voice message telling the core, while ours doesn't.
// The native library and audio player aren't loaded under `flutter test`,
// so the store, the core and the player channel are fakes.
import 'dart:io';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/theme.dart';
import 'package:signal_guilds/viewed.dart';
import 'package:signal_guilds/voice.dart';

class _Guild extends Fake implements Guild {
  final calls = <(String, Map<String, dynamic>)>[];
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    calls.add((method, params));
    return null;
  }
}

class _Store extends Fake implements GuildStore {
  _Store(this.guild);
  @override
  final Guild guild;
  final notices = <String>[];
  final listeners = ChangeNotifier();
  @override
  void addListener(VoidCallback l) => listeners.addListener(l);
  @override
  void removeListener(VoidCallback l) => listeners.removeListener(l);
  @override
  List<Json> messages = [];
  @override
  List<Json>? segmentsOf(String text) => null;
  @override
  Future<Uint8List?> avatarOf(String aci) async => null;
  @override
  void showNotice(String text) => notices.add(text);
  @override
  Future<File> localFile(Json a) async => File('/nonexistent/voice-note.m4a');
}

Json _voice({required bool me, Json? viewed}) => {
      'group': 'g',
      'author': me ? 'me' : 'ada',
      'author_name': me ? 'You' : 'Ada',
      'sent_at': 1765800000000,
      'body': '',
      'is_me': me,
      'attachments': [
        {'id': 'v1', 'content_type': 'audio/aac', 'size': 4000, 'voice': true, 'kind': 'voice'},
      ],
      if (viewed != null) 'viewed': viewed,
    };

Future<void> _show(WidgetTester tester, Widget child) => tester.pumpWidget(MaterialApp(
      theme: buildTheme(),
      home: Scaffold(body: Center(child: child)),
    ));

void main() {
  test('only ours carry a mark', () {
    expect(viewedOf(_voice(me: false)), isNull);
    expect(viewedOf(_voice(me: true, viewed: {'played': true, 'label': 'Played', 'by': ['Ada']}))?['label'], 'Played');
  });

  testWidgets('a 1:1 mark reads Played, and doesn’t open', (tester) async {
    await _show(tester, ViewedMark(store: _Store(_Guild()), msg: const {}, viewed: const {'played': true, 'label': 'Played', 'by': ['Ada']}));
    expect(find.text('Played'), findsOneWidget);
    expect(find.byIcon(Icons.headphones_rounded), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('viewed-mark')));
    await tester.pumpAndSettle();
    expect(find.byType(BottomSheet), findsNothing);
  });

  testWidgets('a group’s mark says who; a tap lists everyone', (tester) async {
    final people = [for (final n in ['Ada', 'Bo', 'Cy']) {'aci': n.toLowerCase(), 'name': n, 'me': false}];
    final viewed = {'played': false, 'label': 'Viewed by Ada and 2 others', 'spoken': 'Viewed by Ada, Bo, Cy', 'by': ['Ada', 'Bo', 'Cy'], 'people': people};
    await _show(tester, ViewedMark(store: _Store(_Guild()), msg: {'viewed': viewed}, viewed: viewed));
    expect(find.text('Viewed by Ada and 2 others'), findsOneWidget);
    expect(find.byIcon(Icons.visibility_outlined), findsOneWidget);
    expect(find.bySemanticsLabel('Viewed by Ada, Bo, Cy'), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('viewed-mark')));
    await tester.pumpAndSettle();
    expect(find.text('Viewed by · 3'), findsOneWidget);
    for (final n in ['Ada', 'Bo', 'Cy']) {
      expect(find.widgetWithText(ListTile, n), findsOneWidget);
    }
  });

  group('the voice player', () {
    const audio = MethodChannel('signal_guilds/audio');
    final played = <String>[];
    setUp(() {
      played.clear();
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger.setMockMethodCallHandler(audio, (call) async {
        played.add(call.method);
        return switch (call.method) {
          'play' || 'status' => {'playing': true, 'position': 0, 'duration': 4000, 'path': '/nonexistent/voice-note.m4a'},
          _ => null,
        };
      });
    });
    tearDown(() => TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger.setMockMethodCallHandler(audio, null));

    Future<void> play(WidgetTester tester, _Store store, Json msg) async {
      await _show(tester, VoicePlayer(store: store, a: (msg['attachments'] as List).first as Json, msg: msg));
      await tester.tap(find.bySemanticsLabel('Play voice message'));
      await tester.pump();
      await tester.pump();
      // Stop: the player's poll timer goes with it.
      await tester.pumpWidget(const SizedBox());
    }

    testWidgets('playing someone’s voice message tells the core', (tester) async {
      final g = _Guild();
      final store = _Store(g);
      await play(tester, store, _voice(me: false));
      expect(played, contains('play'));
      expect([for (final c in g.calls) c.$1], ['viewed']);
      expect(g.calls.single.$2, {'group': 'g', 'author': 'ada', 'sent_at': 1765800000000});
      expect(store.notices, isEmpty);
    });

    testWidgets('playing ours tells no one', (tester) async {
      final g = _Guild();
      await play(tester, _Store(g), _voice(me: true));
      expect(played, contains('play'));
      expect(g.calls, isEmpty);
    });
  });
}
