// One "copied" confirmation (copied.dart, core's copied.rs): Android 13
// and later shows its own over the app, with a preview, so there we put
// the text on the clipboard and say nothing; on Android 12L and earlier
// and on iOS nothing else would say it, so we do. The group link (a
// store's notice) and About's source link (a SnackBar) as the two kinds;
// every other copy goes through the same copyText. Android's level comes
// from MainActivity's sdkInt, answered here; the rule is core's, from the
// host library.

import 'package:flutter/foundation.dart';
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/copied.dart';
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/plain_group.dart' show copyGroupLink;
import 'package:signal_guilds/source_code.dart' show sourceCodeRows;
import 'package:signal_guilds/store.dart' show GuildStore;

const _link = 'https://signal.group/#owls';

class _Guild extends Fake implements Guild {
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async => method == 'group_link' ? _link : null;
}

class _Store extends Fake implements GuildStore {
  @override
  final Guild guild = _Guild();
  final notices = <String>[];
  @override
  void showNotice(String text) => notices.add(text);
  @override
  Future<void> run(Future<dynamic> Function() f) async {
    await f();
  }
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  final messenger = TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
  const files = MethodChannel('signal_guilds/files');
  late List<String?> clipboard;

  /// The phone's Android level, as MainActivity answers it when the app
  /// starts.
  Future<void> android(int api) async {
    messenger.setMockMethodCallHandler(files, (call) async => switch (call.method) {
          'sdkInt' => api,
          // No browser here: About copies its link instead.
          'openUrl' => false,
          _ => null,
        });
    await learnAndroidApi();
  }

  setUp(() {
    setAndroidApiForTest(0);
    clipboard = [];
    messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
      if (call.method == 'Clipboard.setData') clipboard.add((call.arguments as Map)['text'] as String?);
      return null;
    });
  });
  tearDown(() {
    messenger.setMockMethodCallHandler(files, null);
    messenger.setMockMethodCallHandler(SystemChannels.platform, null);
  });

  test('Android 13 and later: copied, and the system says so, not us', () async {
    await android(34);
    expect(appConfirmsCopy(), isFalse);
    final store = _Store();
    await copyGroupLink(store, 'g');
    expect(clipboard, [_link]);
    expect(store.notices, isEmpty, reason: 'Android shows its own over ours');
  });

  test('Android 12L and earlier: we say it, nothing else would', () async {
    await android(32);
    expect(appConfirmsCopy(), isTrue);
    final store = _Store();
    await copyGroupLink(store, 'g');
    expect(clipboard, [_link]);
    expect(store.notices, ['Group link copied.']);
  });

  test('iOS: we say it, whatever an Android level would be', () async {
    await android(34);
    debugDefaultTargetPlatformOverride = TargetPlatform.iOS;
    try {
      final store = _Store();
      await copyGroupLink(store, 'g');
      expect(store.notices, ['Group link copied.']);
    } finally {
      debugDefaultTargetPlatformOverride = null;
    }
  });

  for (final (api, says) in [(34, false), (32, true)]) {
    testWidgets('a SnackBar after a copy: ${says ? 'shown' : 'left to the system'} on API $api', (tester) async {
      await tester.runAsync(() => android(api));
      await tester.pumpWidget(MaterialApp(home: Scaffold(body: Column(children: sourceCodeRows('https://example.org/sigcord')))));
      await tester.tap(find.text('Source code'));
      await tester.pumpAndSettle();
      expect(clipboard, ['https://example.org/sigcord']);
      expect(find.byType(SnackBar), says ? findsOneWidget : findsNothing);
      if (says) expect(find.text('Link copied'), findsOneWidget);
    });
  }
}
