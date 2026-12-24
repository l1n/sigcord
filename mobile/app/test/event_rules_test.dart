// Events draw core's count, card line and form rules
// (guild_core::event_rules, through sg_pure), as the computer does. The
// phone said "0 Events", left an ended event's time out, let an event end
// at its start and offered locked channels. Against fakes.
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/events.dart';
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/pure.dart';
import 'package:signal_guilds/store.dart' show GuildStore, Json;

class _Guild extends Fake implements Guild {
  final calls = <(String, Map<String, dynamic>)>[];
  final answers = <String, dynamic Function(Map<String, dynamic>)>{};

  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    calls.add((method, params));
    return answers[method]?.call(params);
  }

  @override
  Future<dynamic> callApart(String method, [Map<String, dynamic> params = const {}]) => call(method, params);

  Map<String, dynamic> sent(String method) => calls.lastWhere((c) => c.$1 == method).$2;
}

class _Store extends Fake implements GuildStore {
  _Store(this.guild);
  @override
  final _Guild guild;
  @override
  Json? tree = {'categories': const []};
  @override
  Json? members = {'roles': const []};
  @override
  String? serverId = 's';
  @override
  Json? channel;
  @override
  List<Json> events = [];
  @override
  List<Json> allChannels = [];
  final notices = <String>[];
  @override
  void showNotice(String text) => notices.add(text);
  @override
  Future<void> run(Future<dynamic> Function() f) async {
    await f();
  }

  @override
  Future<void> reload() async {}
  @override
  List<Json>? segmentsOf(String text) => [
        {'t': 'text', 'text': text}
      ];
  @override
  List<Json> get memberList => const [];
  @override
  bool can(String p) => p == 'manage_events';
  @override
  Json get eventsSummary => Pure.eventsSummary([for (final e in events) e['status'] as String? ?? '']);
  @override
  void addListener(VoidCallback listener) {}
  @override
  void removeListener(VoidCallback listener) {}
}

Widget _app(Widget home) => MaterialApp(debugShowCheckedModeBanner: false, home: home);

Widget _opener(void Function(BuildContext) open) =>
    _app(Scaffold(body: Builder(builder: (ctx) => TextButton(onPressed: () => open(ctx), child: const Text('open')))));

void main() {
  testWidgets('events: core\'s count, and each card\'s line', (tester) async {
    final store = _Store(_Guild());
    final start = DateTime(2026, 12, 20, 21).millisecondsSinceEpoch;
    store.events = [
      {'id': 'a', 'name': 'Watch party', 'status': 'live', 'start': start, 'channel_name': 'Lounge', 'channel_kind': 'voice'},
      {'id': 'b', 'name': 'Old picnic', 'status': 'ended', 'start': start, 'end': start + 3600000, 'location': 'Park'},
      {'id': 'c', 'name': 'Quiz', 'status': 'cancelled', 'start': start, 'location': 'Pub'},
    ];
    await tester.pumpWidget(_app(EventsScreen(store: store)));
    await tester.pumpAndSettle();
    // Core's title and line, the computer's too.
    expect(find.text('Events'), findsOneWidget);
    expect(find.text('1 upcoming event'), findsOneWidget, reason: 'live counts; ended and cancelled don\'t');
    expect(find.text('Happening now'), findsOneWidget);
    expect(find.text('Cancelled'), findsOneWidget);
    // Ended says when, as the computer does.
    expect(find.textContaining('Ended · '), findsOneWidget);
    // A voice channel's name beside its kind's icon, no "#", as on the
    // computer's card.
    expect(find.text('#Lounge'), findsNothing);
    expect(find.byIcon(Icons.volume_up_rounded), findsOneWidget, reason: 'core’s icon for its kind, as the channel list’s');

    store.events = [];
    await tester.pumpWidget(_app(EventsScreen(key: const ValueKey(2), store: store)));
    await tester.pumpAndSettle();
    expect(find.text('Events'), findsOneWidget);
    // Core's empty words for one who may schedule.
    expect(find.text('No upcoming events'), findsOneWidget);
    expect(find.text('Schedule one for a watch party, a meeting or a game night.'), findsOneWidget);
  });

  testWidgets('an event\'s form: core\'s channels, caps and words', (tester) async {
    final guild = _Guild();
    final store = _Store(guild);
    store.allChannels = [
      {'id': 'staff', 'name': 'staff', 'kind': 'text', 'locked': true},
      {'id': 'gen', 'name': 'general', 'kind': 'text'},
      {'id': 'lounge', 'name': 'Lounge', 'kind': 'voice'},
    ];
    await tester.pumpWidget(_opener((ctx) => showEventForm(ctx, store)));
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    // Discord's caps, from core.
    final nameBox = tester.widget<TextField>(find.widgetWithText(TextField, 'Event Topic'));
    expect(nameBox.maxLength, 100);
    expect(tester.widget<TextField>(find.widgetWithText(TextField, 'Description')).maxLength, 1000);
    // Starts at the next whole hour here.
    final next = DateTime.fromMillisecondsSinceEpoch(Pure.eventDefaultStart());
    expect((next.minute, next.second, next.isAfter(DateTime.now())), (0, 0, true));
    // A channel it may be in, the locked one left out.
    await tester.tap(find.byType(DropdownButtonFormField<String>));
    await tester.pumpAndSettle();
    // Each named as core names it: no "#" before a voice channel.
    expect(find.text('#general'), findsWidgets);
    expect(find.text('Lounge'), findsWidgets);
    expect(find.text('#Lounge'), findsNothing);
    expect(find.text('#staff'), findsNothing);
    await tester.tap(find.text('#general').last);
    await tester.pumpAndSettle();
    // Somewhere else, with no place: core's words.
    await tester.enterText(find.widgetWithText(TextField, 'Event Topic'), 'Picnic');
    await tester.tap(find.text('Somewhere Else'));
    await tester.pumpAndSettle();
    // The form's title and its button both say it, as on the computer.
    await tester.tap(find.text('Create Event').last);
    await tester.pumpAndSettle();
    expect(find.text('Say where it is: pick a channel, or type a place.'), findsOneWidget);
    expect(guild.calls.where((c) => c.$1 == 'create_event'), isEmpty);
  });
}
