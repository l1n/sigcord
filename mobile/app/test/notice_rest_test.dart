// Notices rest above the composer in a channel and a DM (messages.dart's
// ChannelView under home's NoticeLift), as the desktop's toasts do, not
// over it where Flutter puts a SnackBar; and follow it when it grows (a
// reply's bar). Where exactly is core's (present::notice_bottom, the host
// library); the session is a fake. The thread's is in thread_files_test.

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/messages.dart' show ChannelView;
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/notice_lift.dart';
import 'package:signal_guilds/store.dart' show GuildStore;
import 'package:signal_guilds/theme.dart';

class _Guild extends Fake implements Guild {
  final _changes = StreamController<Map<String, dynamic>>.broadcast();
  @override
  Stream<Map<String, dynamic>> get changes => _changes.stream;
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async =>
      const {'messages', 'follow_targets'}.contains(method) ? <dynamic>[] : null;
}

Finder get _notice => find.descendant(of: find.byType(SnackBar), matching: find.byType(Material)).first;

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  for (final ch in [
    {'group': 'g1', 'name': 'general', 'kind': 'text', 'can_send': true, 'joined': true},
    {'group': 'g2', 'name': 'Ada', 'kind': 'dm', 'peer': 'ada', 'can_send': true, 'joined': true},
  ]) {
    testWidgets('a notice in a ${ch['kind'] == 'dm' ? 'DM' : 'channel'} rests just above its composer, and follows it up', (tester) async {
      tester.view.physicalSize = const Size(390 * 3, 844 * 3);
      tester.view.devicePixelRatio = 3;
      tester.view.viewPadding = const FakeViewPadding(bottom: 34 * 3);
      tester.view.padding = const FakeViewPadding(bottom: 34 * 3);
      addTearDown(tester.view.reset);
      final store = GuildStore(_Guild());
      await tester.runAsync(() => store.selectChannel(ch));
      await tester.pumpWidget(MaterialApp(
        theme: buildTheme(),
        home: NoticeLift(child: Scaffold(body: ListenableBuilder(listenable: store, builder: (_, __) => ChannelView(store: store)))),
      ));
      await tester.pump();
      final context = tester.element(find.byType(ChannelView));
      ScaffoldMessenger.of(context).showSnackBar(const SnackBar(content: Text('Group link copied.'), duration: Duration(minutes: 1)));
      await tester.pumpAndSettle();

      // Where the messages end: the composer's top, and the typing line's.
      var under = tester.getRect(find.byType(NoticeClear)).top;
      var box = tester.getRect(find.byType(TextField));
      var notice = tester.getRect(_notice);
      expect(notice.bottom, closeTo(under - 8, 0.5), reason: '8 px above the composer');
      expect(notice.bottom, lessThan(box.top), reason: 'never over the box');

      // A reply's bar over the box: the notice goes up with it.
      store.setReply({'group': ch['group'], 'author': 'ada', 'author_name': 'Ada', 'sent_at': 1, 'body': 'which owl?'});
      await tester.pumpAndSettle();
      expect(find.textContaining('Replying to '), findsOneWidget);
      final higher = tester.getRect(find.byType(NoticeClear)).top;
      expect(higher, lessThan(under - 20), reason: 'the reply bar sits over the composer');
      under = higher;
      box = tester.getRect(find.byType(TextField));
      notice = tester.getRect(_notice);
      expect(notice.bottom, closeTo(under - 8, 0.5), reason: 'still just above it');
      expect(notice.bottom, lessThan(box.top));

      ScaffoldMessenger.of(context).clearSnackBars();
      await tester.pumpWidget(const SizedBox());
    });
  }
}
