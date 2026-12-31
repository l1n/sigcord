// iOS Ad Hoc builds hearing of newer ones (lib/updates_ios.dart): core's
// watcher offers the install page (guild_core::updates reads the post, and
// its tests and tests/vectors/update_post.json pin how), and Install opens
// it, against a fake bridge and a fake native side.
import 'dart:async';
import 'dart:convert';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/updates.dart';
import 'package:signal_guilds/updates_ios.dart';

const pub = '0f9a3b5c-1d2e-4f60-8a7b-9c0d1e2f3a4b';
const groupLink = 'https://signal.group/#CjQKIAbc';
final cfg = UpdateConfig(jsonEncode({'invite_link': groupLink, 'publishers': [pub]}));
const page = 'https://example.org/sigcord/';

/// Core's offer of an iOS build (its OfferView).
Map<String, dynamic> iosOffer(String name, int code, {int at = 1, String link = page}) => {
      'key': '$pub:$at:$code',
      'platform': 'ios',
      'name': name,
      'build': '$code',
      'build_text': '$code',
      'code': code,
      'file': null,
      'link': link,
      'author': pub,
      'sent_at': at,
    };

/// Core's watcher, as far as the updater uses it on iOS (no downloads).
class FakeBridge {
  final log = <String>[];
  final changes = StreamController<Map<String, dynamic>>.broadcast(sync: true);
  Map<String, dynamic>? watched;
  Map<String, dynamic> view = {'phase': 'idle', 'group': 'G', 'offer': null, 'path': null, 'error': null};

  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    log.add(method);
    switch (method) {
      case 'update_watch':
        watched = params;
        return {'enabled': true, ...view};
    }
    fail('unexpected call $method');
  }

  /// What core offers: its first answer, or a change once watching.
  void offer(Map<String, dynamic>? o) {
    view = {...view, 'offer': o};
    if (watched != null) changes.add({'type': 'update', ...view});
  }
}

/// An Ad Hoc build: knows its number, opens links, has no Updater.kt.
class FakeIosNative extends UpdateNative {
  int code = 612190000;
  bool opens = true;
  final opened = <String>[];

  @override
  bool get opensLinks => true;
  @override
  Future<bool> open(String url) async {
    opened.add(url);
    return opens;
  }

  @override
  Future<({String name, int code})?> installed() async => (name: '', code: code);
  @override
  Future<String?> dir() async => fail('iOS keeps no downloads');
  @override
  Future<void> notify(UpdateOffer o) async {}
  @override
  Future<int?> takeLaunch() async => null;
  @override
  Future<String> check(String path, int code) async => fail('iOS never checks a file');
  @override
  Future<String> install(String path, int code, {bool auto = false}) async => fail('iOS never installs a file');
  @override
  Future<void> resumed() async {}
  @override
  void onResult(void Function(Map<String, dynamic> r) f) {}
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  test('builds not made by ./dev ios-adhoc know no number, so never look', () {
    expect(adhocBuild, 0);
  });

  group('the watcher on iOS', () {
    late FakeBridge bridge;
    late FakeIosNative native;
    late UpdateWatcher w;

    setUp(() {
      bridge = FakeBridge();
      native = FakeIosNative();
      w = UpdateWatcher(call: bridge.call, callApart: bridge.call, changes: bridge.changes.stream, native: native, config: () async => cfg);
    });
    tearDown(() => w.dispose());

    test('core watches for iOS posts, with no folder or downloads; Install opens the page', () async {
      bridge.offer(iosOffer('1.0.1', 612190001, at: 2));
      await w.start();
      expect(bridge.log, ['update_watch']);
      expect(bridge.watched, {'config': cfg.text, 'platform': 'ios', 'installed': 612190000, 'fetch': false});
      expect((w.group, w.offer?.code, w.offer?.link), ('G', 612190001, page));
      await w.install();
      expect(native.opened, [page]);
      expect((w.phase, w.error), ('idle', null), reason: 'iOS asks from there; nothing to wait for');
      expect(bridge.log, ['update_watch'], reason: 'nothing to fetch');
    });

    test('an App Store build looks for none, and lists the update group an Ad Hoc build hid', () async {
      final store = UpdateWatcher(call: bridge.call, callApart: bridge.call, changes: bridge.changes.stream, native: native, config: () async => cfg, flavour: 'app-store');
      addTearDown(store.dispose);
      bridge.offer(iosOffer('1.0.1', 612190001, at: 2));
      await store.start();
      expect(bridge.log, ['update_off'], reason: 'the store updates it, whatever its files say');
      expect((store.group, store.offer, store.watching), (null, null, false));
    });

    test('a page that won’t open says so, and Try again tries again', () async {
      bridge.offer(iosOffer('1.0.1', 612190001));
      native.opens = false;
      await w.start();
      await w.install();
      expect((w.phase, w.error), ('failed', 'Couldn’t open $page'));
      native.opens = true;
      await w.install();
      expect(native.opened, [page, page]);
      expect((w.phase, w.error), ('idle', null), reason: 'the banner offers it again, not the old error');
    });
  });

  testWidgets('the banner names the version and where it installs from', (tester) async {
    final bridge = FakeBridge()..offer(iosOffer('1.0.1', 612190001));
    final native = FakeIosNative();
    final w = UpdateWatcher(call: bridge.call, callApart: bridge.call, changes: bridge.changes.stream, native: native, config: () async => cfg);
    addTearDown(w.dispose);
    await tester.pumpWidget(MaterialApp(home: Scaffold(body: Column(children: [UpdateBanner(updates: w), const Text('chat')]))));
    await tester.runAsync(() => w.start());
    await tester.pump();
    expect(find.text('sigcord 1.0.1 is available: install it from example.org'), findsOneWidget);
    await tester.tap(find.text('Install'));
    await tester.pump();
    expect(native.opened, [page]);
    await tester.tap(find.byTooltip('Not now'));
    await tester.pump();
    expect(find.byIcon(Icons.system_update_rounded), findsNothing);
  });
}
