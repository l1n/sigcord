// Somebody we've never written to writes while we type to them: their request
// takes the composer's place, and after Accept what we typed is there again,
// with the message it answers (docs/design/message-requests.md). Core says
// when a chat is a request; the session is a fake.
import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/dms.dart' show RequestBar;
import 'package:signal_guilds/messages.dart' show ChannelView;
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/store.dart' show GuildStore;
import 'package:signal_guilds/theme.dart';

class _Guild extends Fake implements Guild {
  final _changes = StreamController<Map<String, dynamic>>.broadcast();
  @override
  Stream<Map<String, dynamic>> get changes => _changes.stream;
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async =>
      const {'messages', 'follow_targets'}.contains(method) ? <dynamic>[] : null;
  @override
  Future<dynamic> callApart(String method, [Map<String, dynamic> params = const {}]) => call(method, params);
}

Map<String, dynamic> _chat({required bool request}) => {'group': 'ada-dm', 'name': 'Ada', 'kind': 'dm', 'can_send': true, 'request': request};

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  testWidgets('a request that comes while we type keeps the draft and the reply', (tester) async {
    final store = GuildStore(_Guild());
    Future<void> shown({required bool request}) async {
      await store.selectChannel(_chat(request: request));
      await tester.pumpWidget(MaterialApp(theme: buildTheme(), home: Scaffold(body: ListenableBuilder(listenable: store, builder: (ctx, _) => ChannelView(store: store)))));
      await tester.pump(const Duration(milliseconds: 100));
    }

    await shown(request: false);
    final reply = {'group': 'g1', 'author': 'ada', 'author_name': 'Ada', 'sent_at': 42, 'body': 'who wants my ticket?'};
    store.setReply(reply);
    await tester.enterText(find.byType(TextField), 'me please');
    await tester.pump();

    store.channel = _chat(request: true);
    store.setReply(reply);
    await tester.pump();
    expect(find.byType(RequestBar), findsOneWidget);
    expect(find.byType(TextField), findsNothing);
    expect(find.byTooltip('Cancel the reply'), findsNothing);

    store.channel = _chat(request: false);
    store.setReply(reply);
    await tester.pump();
    expect(find.byType(RequestBar), findsNothing);
    expect(tester.widget<TextField>(find.byType(TextField)).controller!.text, 'me please');
    expect(find.byTooltip('Cancel the reply'), findsOneWidget);
    await tester.pumpWidget(const SizedBox());
  });
}
