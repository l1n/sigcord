// Join a server draws core's words (guild_core::invite_words, through
// sg_pure), as the computer does: a link's preview line, and what Join
// says once asked or in. The phone wrote its own ("Asks to join",
// "You're in this server." for a plain group too). Against fakes.
import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/discover.dart' show ListingCard;
import 'package:signal_guilds/invites.dart' show JoinRequestsScreen, JoinServerScreen;
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/store.dart' show GuildStore, Json;

class _Guild extends Fake implements Guild {
  final calls = <(String, Map<String, dynamic>)>[];
  final changesOut = StreamController<Json>.broadcast();
  @override
  Stream<Json> get changes => changesOut.stream;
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
  void addListener(VoidCallback listener) {}
  @override
  void removeListener(VoidCallback listener) {}
}

Widget _app(Widget home) => MaterialApp(debugShowCheckedModeBanner: false, home: home);


void main() {
  testWidgets('Join Requests follows who asks and what they’re called', (tester) async {
    final guild = _Guild();
    final store = _Store(guild);
    var asked = [
      {'aci': 'ada', 'name': 'Someone'}
    ];
    guild.answers['join_requests'] = (_) => asked;
    await tester.pumpWidget(_app(JoinRequestsScreen(store: store)));
    await tester.pumpAndSettle();
    expect(find.text('Someone'), findsOneWidget);
    asked = [
      {'aci': 'ada', 'name': 'Ada'},
      {'aci': 'linus', 'name': 'Linus'},
    ];
    guild.changesOut.add({'type': 'members', 'server': 's'});
    await tester.pumpAndSettle();
    expect((find.text('Someone').evaluate().length, find.text('Ada').evaluate().length, find.text('Linus').evaluate().length), (0, 1, 1));
    // It fails behind the page's back: what's shown stays, and says nothing.
    guild.answers['join_requests'] = (_) => throw 'gone';
    guild.changesOut.add({'type': 'servers'});
    await tester.pumpAndSettle();
    expect(find.text('Ada'), findsOneWidget);
    expect(store.notices, isEmpty);
  });

  testWidgets('Join a server: core\'s preview line, then its words once asked or in', (tester) async {
    final guild = _Guild();
    final store = _Store(guild);
    Json preview({bool requested = false, bool joined = false, bool server = false}) =>
        {'title': 'Book club', 'member_count': 3, 'server': server, 'approval': true, 'requested': requested, 'joined': joined};
    guild.answers['preview_invite'] = (_) => preview();
    guild.answers['join_by_link'] = (_) => preview(requested: true);
    await tester.pumpWidget(_app(JoinServerScreen(store: store, url: 'https://signal.group/#abc')));
    await tester.pumpAndSettle();
    expect(find.text('3 members · Signal group · An admin approves new members'), findsOneWidget);
    await tester.tap(find.text('Ask to Join'));
    await tester.pumpAndSettle();
    expect(find.text("Asked to join. You'll be in once an admin lets you in."), findsOneWidget);

    // In: where it shows, a plain group with the chats.
    guild.answers['preview_invite'] = (_) => preview(joined: true);
    await tester.pumpWidget(_app(JoinServerScreen(key: const ValueKey(2), store: store, url: 'https://signal.group/#abc')));
    await tester.pumpAndSettle();
    expect(find.text("You're in. It shows with your chats."), findsOneWidget);
  });

  testWidgets("Discover: back from asking, a server's card says so, and looks again next time", (tester) async {
    final guild = _Guild();
    final store = _Store(guild);
    Json preview({bool requested = false, bool joined = false}) =>
        {'title': 'Book club', 'member_count': 3, 'server': true, 'approval': true, 'requested': requested, 'joined': joined};
    const url = 'https://signal.group/#discover-card';
    Widget card(int opened) => _app(Scaffold(
        body: ListingCard(key: ValueKey(opened), store: store, listing: const {'url': url, 'name': 'Book club', 'directory': 'Owls', 'channel': 'servers'})));
    guild.answers['preview_invite'] = (_) => preview();
    guild.answers['join_by_link'] = (_) => preview(requested: true);
    await tester.pumpWidget(card(1));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Ask to Join'));
    await tester.pumpAndSettle();
    guild.answers['preview_invite'] = (_) => preview(requested: true);
    await tester.tap(find.text('Ask to Join'));
    await tester.pumpAndSettle();
    await tester.pageBack();
    await tester.pumpAndSettle();
    expect(find.text('Asked'), findsOneWidget);
    expect(find.text('Ask to Join'), findsNothing);

    // Let in since: Discover opened again knows.
    guild.answers['preview_invite'] = (_) => preview(joined: true);
    await tester.pumpWidget(card(2));
    await tester.pumpAndSettle();
    expect(find.text('Joined'), findsOneWidget);
  });
}
