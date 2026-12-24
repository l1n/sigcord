// A send core refuses (AutoMod, a timeout, no permission) keeps what was
// typed and the reply, as the computer's composer and the phone's thread
// composer do; the channel's composer cleared them first and lost them.
// Core's words are the notice (NativeError.text). The session is a fake.
import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/messages.dart' show ChannelView;
import 'package:signal_guilds/native.dart' show Guild, NativeError;
import 'package:signal_guilds/store.dart' show GuildStore;
import 'package:signal_guilds/theme.dart';

class _Guild extends Fake implements Guild {
  final calls = <(String, Map<String, dynamic>)>[];
  NativeError? refuse;
  final _changes = StreamController<Map<String, dynamic>>.broadcast();
  @override
  Stream<Map<String, dynamic>> get changes => _changes.stream;
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    calls.add((method, params));
    if (method == 'start_text' && refuse != null) throw refuse!;
    return const {'messages', 'follow_targets'}.contains(method) ? <dynamic>[] : null;
  }

  Iterable<Map<String, dynamic>> sent(String method) => calls.where((c) => c.$1 == method).map((c) => c.$2);
}

const _blocked = 'Your message was blocked by Night Owls’s AutoMod: it has a word the server blocks.';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  final messenger = TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
  setUp(() => messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
        if (call.method == 'Clipboard.hasStrings') return {'value': false};
        return null;
      }));
  tearDown(() => messenger.setMockMethodCallHandler(SystemChannels.platform, null));

  test('a refused send keeps the reply; a taken one closes it', () async {
    final g = _Guild()..refuse = NativeError('blocked by AutoMod: word', code: 'automod', text: _blocked);
    final store = GuildStore(g);
    await store.selectChannel(const {'group': 'g1', 'name': 'general', 'kind': 'text', 'can_send': true});
    final reply = {'author': 'ada', 'sent_at': 42, 'body': 'who’s coming?'};
    store.replyTo = reply;
    expect(await store.send('me, darn it'), isFalse);
    expect(store.replyTo, same(reply));
    expect(store.notice, _blocked, reason: 'core’s words');
    g.refuse = null;
    expect(await store.send('me!'), isTrue);
    expect(g.sent('start_text').last['reply_to'], {'author': 'ada', 'sent_at': 42});
    expect(store.replyTo, isNull);
  });

  testWidgets('refused, the text comes back to the box', (tester) async {
    final g = _Guild()..refuse = NativeError('you\'re timed out in this server', code: 'timed_out', text: 'You’re timed out.');
    final store = GuildStore(g);
    await tester.runAsync(() => store.selectChannel(const {'group': 'g1', 'name': 'general', 'kind': 'text', 'can_send': true, 'joined': true}));
    await tester.pumpWidget(MaterialApp(
      theme: buildTheme(),
      home: Scaffold(body: ListenableBuilder(listenable: store, builder: (_, __) => ChannelView(store: store))),
    ));
    await tester.pump();
    await tester.enterText(find.byType(TextField), 'on my way');
    await tester.pump();
    await tester.tap(find.widgetWithIcon(IconButton, Icons.send_rounded));
    for (var i = 0; i < 5; i++) {
      await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 20)));
      await tester.pump();
    }
    expect(g.sent('start_text').single['text'], 'on my way');
    expect(tester.widget<TextField>(find.byType(TextField)).controller!.text, 'on my way');
    await tester.pumpWidget(const SizedBox());
  });
}
