// A send core refuses because the view was behind: we left the group, or it
// went announcement-only ("Only admins") while the chat still showed an open
// box. As a timeout or a missing permission already did, "not_joined" and
// "admins_only" reload the channel list, so the open chat catches up with
// what core holds us to and the box closes, instead of inviting the same
// refused send again (DESIGN.md, Announcement-only groups), its hint saying
// why in core's words (the channel view's send_refusal, the desktop's closed
// box too). The session is a fake whose channel list says what core now
// says.
import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/messages.dart' show ChannelView;
import 'package:signal_guilds/native.dart' show Guild, NativeError;
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/theme.dart';

class _Guild extends Fake implements Guild {
  _Guild(this.channel);

  /// The open chat as core's channel list has it now.
  Json channel;
  NativeError? refuse;
  final calls = <(String, Json)>[];
  final _changes = StreamController<Json>.broadcast();

  @override
  Stream<Json> get changes => _changes.stream;
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    calls.add((method, params));
    if (method == 'start_text' && refuse != null) throw refuse!;
    return switch (method) {
      'channels' => {
          'categories': [
            {'name': 'Text', 'channels': [channel]}
          ]
        },
      'messages' || 'follow_targets' || 'events' || 'animated_emoji' => <dynamic>[],
      _ => null,
    };
  }

  int count(String method) => calls.where((c) => c.$1 == method).length;
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  final messenger = TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
  setUp(() => messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
        if (call.method == 'Clipboard.hasStrings') return {'value': false};
        return null;
      }));
  tearDown(() => messenger.setMockMethodCallHandler(SystemChannels.platform, null));

  for (final (code, kind, text, now) in [
    (
      'admins_only',
      'announcement',
      'Only admins can post in this announcement channel.',
      <String, dynamic>{'can_send': false, 'joined': true, 'send_refusal': 'Only admins can post in this announcement channel.'},
    ),
    (
      'not_joined',
      'text',
      "You're not in this channel yet.",
      <String, dynamic>{'can_send': false, 'joined': false, 'send_refusal': "You're not in this channel yet."},
    ),
  ]) {
    testWidgets('a "$code" refusal reloads the channels and the box closes', (tester) async {
      final open = <String, dynamic>{'group': 'g1', 'name': 'news', 'kind': kind, 'can_send': true, 'joined': true};
      final g = _Guild(open)..refuse = NativeError('refused', code: code, text: text);
      final store = GuildStore(g)..serverId = 'srv';
      await tester.runAsync(() => store.selectChannel(open));
      await tester.pumpWidget(MaterialApp(
        theme: buildTheme(),
        home: Scaffold(body: ListenableBuilder(listenable: store, builder: (_, __) => ChannelView(store: store))),
      ));
      await tester.pump();
      // Core has since heard otherwise; the view hasn't.
      g.channel = {...open, ...now};
      final before = g.count('channels');
      await tester.enterText(find.byType(TextField), 'hello?');
      await tester.pump();
      await tester.tap(find.widgetWithIcon(IconButton, Icons.send_rounded));
      for (var i = 0; i < 5; i++) {
        await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 20)));
        await tester.pump();
      }
      expect(store.notice, text, reason: 'core’s words');
      expect(g.count('channels'), before + 1, reason: 'the channel list is read again');
      expect(store.channel?['can_send'], false);
      final box = tester.widget<TextField>(find.byType(TextField));
      expect(box.enabled, isFalse, reason: 'the box closes');
      expect(box.decoration?.hintText, text, reason: 'saying why in core’s words, as the refusal did');
      await tester.pumpWidget(const SizedBox());
    });
  }
}
