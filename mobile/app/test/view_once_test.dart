// View-once media (view_once.dart; DESIGN.md, View-once media): the
// bubble's states (View photo / View video, Viewed, ours as Photo / Video,
// and one stored before view-once was kept), opening it once into a
// viewer with no Save, Share or Go to message, closing it (which asks the
// core to delete what it left), the cover while the screen is captured,
// and an open the core refuses. The native library isn't loaded under
// `flutter test`, so the store and the core are fakes.
import 'dart:convert';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/image_viewer.dart' show MediaViewer;
import 'package:signal_guilds/native.dart' show Guild, NativeError;
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/theme.dart';
import 'package:signal_guilds/view_once.dart';

/// A 1×1 PNG.
final _png = base64Decode('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==');

class _Guild extends Fake implements Guild {
  _Guild({this.refuse});
  final NativeError? refuse;
  final calls = <String>[];
  int opens = 0;
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    calls.add(method);
    if (method != 'open_view_once') return null;
    if (refuse != null) throw refuse!;
    // As the core: once only.
    if (opens++ > 0) throw NativeError('this view-once media has been viewed');
    return {'video': false, 'content_type': 'image/png', 'data': base64Encode(_png)};
  }
}

class _Store extends Fake implements GuildStore {
  _Store(this.guild);
  @override
  final Guild guild;
  final notices = <String>[];
  @override
  void showNotice(String text) => notices.add(text);
}

Json _msg(String? state, {bool video = false, bool me = false}) => {
      'group': 'g',
      'author': me ? 'me' : 'ada',
      'author_name': 'Ada',
      'sent_at': 1765800000000,
      'body': '',
      'attachments': const [],
      'view_once': true,
      'is_me': me,
      // With core's words for it (OnceView::new), as the view carries them.
      if (state != null)
        'once': {
          'video': video,
          'state': state,
          'label': switch (state) {
            'unopened' => video ? 'View video' : 'View photo',
            'sent' => video ? 'Video' : 'Photo',
            _ => 'Viewed',
          },
        },
    };

Future<void> _show(WidgetTester tester, _Store store, Json msg) => tester.pumpWidget(MaterialApp(
      theme: buildTheme(),
      home: Scaffold(body: Center(child: ViewOnceBubble(store: store, msg: msg))),
    ));

void main() {
  test('the bubble shows core’s words, and opens only unopened', () {
    expect(onceLook(_msg('unopened')).label, 'View photo');
    expect(onceLook(_msg('unopened', video: true)).label, 'View video');
    expect(onceLook(_msg('sent', video: true, me: true)).label, 'Video');
    // Whatever core says, the bubble says: no words of its own.
    final m = _msg('unopened');
    (m['once'] as Map)['label'] = 'Voir la photo';
    expect(onceLook(m).label, 'Voir la photo');
    // Without core's view of it: never openable.
    expect((onceLook(_msg(null)).label, onceLook(_msg(null)).canOpen), ('', false));
    expect([for (final s in ['unopened', 'viewed', 'sent']) onceLook(_msg(s)).canOpen], [true, false, false]);
  });

  testWidgets('viewed and ours don’t open', (tester) async {
    final g = _Guild();
    for (final m in [_msg('viewed'), _msg('sent', me: true), _msg(null)]) {
      await _show(tester, _Store(g), m);
      final label = onceLook(m).label;
      if (label.isNotEmpty) expect(find.bySemanticsLabel(label), findsOneWidget, reason: 'said once');
      await tester.tap(find.byType(ViewOnceBubble));
      await tester.pumpAndSettle();
      expect(find.byType(MediaViewer), findsNothing);
    }
    expect(g.calls, isEmpty);
  });

  testWidgets('one tap opens it once, with nothing to save or share; closing ends it', (tester) async {
    final g = _Guild();
    final store = _Store(g);
    await _show(tester, store, _msg('unopened'));
    expect(find.text('View photo'), findsOneWidget);
    expect(find.byKey(const ValueKey('view-once-unopened')), findsOneWidget);
    await tester.tap(find.text('View photo'));
    await tester.pumpAndSettle();
    expect(find.byType(MediaViewer), findsOneWidget);
    expect(find.byType(Image), findsWidgets);
    expect(find.text('View-once photo'), findsOneWidget);
    for (final k in ['viewer-save', 'viewer-share', 'viewer-goto', 'viewer-link']) {
      expect(find.byKey(ValueKey(k)), findsNothing, reason: k);
    }
    expect(find.text('Save'), findsNothing);
    expect(find.text('Share'), findsNothing);
    expect(g.calls, ['open_view_once']);

    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(find.byType(MediaViewer), findsNothing);
    expect(g.calls, ['open_view_once', 'close_view_once'], reason: 'the core deletes what the view left');
  });

  testWidgets('leaving the app ends the view', (tester) async {
    final g = _Guild();
    await _show(tester, _Store(g), _msg('unopened'));
    await tester.tap(find.text('View photo'));
    await tester.pumpAndSettle();
    expect(find.byType(MediaViewer), findsOneWidget);
    // Going out of view: blanked at once, before the app switcher's
    // snapshot, then closed.
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    await tester.pump();
    expect(find.byKey(const ValueKey('view-once-away')), findsOneWidget);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.hidden);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.paused);
    await tester.pump();
    // Frames stop while it's away; back again, it's gone.
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.hidden);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await tester.pumpAndSettle();
    expect(find.byType(MediaViewer), findsNothing);
    expect(g.calls.last, 'close_view_once');
  });

  testWidgets('covered while the screen is captured (iOS)', (tester) async {
    await _show(tester, _Store(_Guild()), _msg('unopened'));
    await tester.tap(find.text('View photo'));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('view-once-hidden')), findsNothing);
    ViewOnceNative.captured.value = true;
    await tester.pump();
    expect(find.byKey(const ValueKey('view-once-hidden')), findsOneWidget);
    expect(find.text('Hidden while your screen is being recorded or shared'), findsOneWidget);
    ViewOnceNative.captured.value = false;
    await tester.pump();
    expect(find.byKey(const ValueKey('view-once-hidden')), findsNothing);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
  });

  testWidgets('an open the core refuses says why and shows nothing', (tester) async {
    final store = _Store(_Guild(refuse: NativeError('can’t reach Signal’s file servers', code: 'unreachable')));
    await _show(tester, store, _msg('unopened'));
    await tester.tap(find.text('View photo'));
    await tester.pumpAndSettle();
    expect(find.byType(MediaViewer), findsNothing);
    expect(store.notices.single, contains('this network'));
  });
}
