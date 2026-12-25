// Our own Signal username on the phone (own_username.dart): in My profile
// with its link, code, copies and share, in the status sheet as one tap, and
// both following core. The view is core's own, from its demo.

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:qr_flutter/qr_flutter.dart';
import 'package:signal_guilds/copied.dart' show setAndroidApiForTest;
import 'package:signal_guilds/my_profile.dart';
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/profiles.dart' show showMyStatus;
import 'package:signal_guilds/store.dart';

import 'core_demo.dart';

/// Core's view with the demo's username, once it has read it.
Future<Map<String, dynamic>> _demoView(WidgetTester tester) async {
  final demo = CoreDemo.start();
  addTearDown(demo.stop);
  return (await tester.runAsync(() async {
    for (var i = 0; i < 600; i++) {
      final v = demo.call('own_username') as Map<String, dynamic>;
      if (v['name'] != null) return v;
      await Future<void>.delayed(const Duration(milliseconds: 50));
    }
    throw StateError('the demo never read its username');
  }))!;
}

class _Guild extends Fake implements Guild {
  _Guild(this.view);
  Map<String, dynamic> view;
  final out = StreamController<Map<String, dynamic>>.broadcast();

  /// The phone changed it: core says the account's record was read again.
  void now(Map<String, dynamic> v) {
    view = v;
    out.add({'type': 'servers'});
  }

  @override
  Stream<Map<String, dynamic>> get changes => out.stream;

  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async => switch (method) {
        'own_username' => view,
        'my_profile' => {'given_name': 'Ada', 'family_name': '', 'about': '', 'about_emoji': '', 'has_avatar': false},
        'my_presence' => <String, dynamic>{'share': false, 'state': 'online', 'choices': <dynamic>[], 'clear_after': <dynamic>[]},
        _ => null,
      };
}

class _Store extends GuildStore {
  _Store(_Guild super.g) {
    me = 'a' * 36;
  }
  final notices = <String>[];
  @override
  void showNotice(String text) => notices.add(text);
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  final messenger = TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
  const files = MethodChannel('signal_guilds/files');
  late List<String?> copied;
  late List<Object?> shared;

  setUp(() {
    copied = [];
    shared = [];
    setAndroidApiForTest(0);
    messenger.setMockMethodCallHandler(files, (call) async {
      if (call.method == 'shareText') shared.add((call.arguments as Map)['text']);
      return null;
    });
    messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
      if (call.method == 'Clipboard.setData') copied.add((call.arguments as Map)['text'] as String?);
      return null;
    });
  });
  tearDown(() {
    messenger.setMockMethodCallHandler(files, null);
    messenger.setMockMethodCallHandler(SystemChannels.platform, null);
  });

  void phoneSize(WidgetTester tester) {
    tester.view.physicalSize = const Size(1080, 4000);
    tester.view.devicePixelRatio = 2.5;
    addTearDown(tester.view.reset);
  }

  testWidgets('My profile shows it, copies it, shares its link, and follows the phone', (tester) async {
    phoneSize(tester);
    final view = await _demoView(tester);
    final link = view['link'] as String;
    final guild = _Guild(view);
    final notices = <String>[];
    await tester.pumpWidget(MaterialApp(home: MyProfileScreen(call: guild.call, me: 'a' * 36, changes: guild.changes, say: notices.add)));
    await tester.pumpAndSettle();

    expect(find.text('USERNAME'), findsOneWidget);
    expect(find.text('moonlit.27'), findsOneWidget);
    expect(find.text(view['note'] as String), findsOneWidget);
    expect(find.byType(QrImageView), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('own-username-copy')));
    await tester.tap(find.byKey(const ValueKey('own-username-copy-link')));
    await tester.tap(find.byKey(const ValueKey('own-username-share')));
    await tester.pump();
    expect(copied, ['moonlit.27', link]);
    expect(notices, ['Username copied.', 'Username link copied.']);
    expect(shared, [link]);

    // The link reset: the code is drawn for the new one.
    final reset = link.replaceRange(link.length - 4, null, 'moth');
    guild.now({...view, 'link': reset});
    await tester.pumpAndSettle();
    expect(find.text(reset), findsOneWidget);
    expect(find.text(link), findsNothing);

    // Removed on the phone: said so, with nothing left to copy or share.
    guild.now({...view, 'name': null, 'link': null, 'link_note': null, 'none': 'No username yet'});
    await tester.pumpAndSettle();
    expect(find.text('No username yet'), findsOneWidget);
    expect(find.byType(QrImageView), findsNothing);
    expect(find.byKey(const ValueKey('own-username-copy')), findsNothing);
    expect(find.byKey(const ValueKey('own-username-share')), findsNothing);
  });

  testWidgets('the status sheet copies it in one tap, and has no row without one', (tester) async {
    phoneSize(tester);
    final view = await _demoView(tester);
    final guild = _Guild(view);
    final store = _Store(guild);
    await tester.pumpWidget(MaterialApp(
      home: Scaffold(body: Builder(builder: (ctx) => TextButton(onPressed: () => showMyStatus(ctx, store), child: const Text('open')))),
    ));
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Copy Username'));
    await tester.pumpAndSettle();
    expect(copied, ['moonlit.27']);
    expect(store.notices, ['Username copied.']);
    expect(find.text('Your status'), findsNothing, reason: 'the sheet closed');

    guild.now({...view, 'name': null, 'link': null});
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    expect(find.text('Your status'), findsOneWidget);
    expect(find.text('Copy Username'), findsNothing);
  });
}
