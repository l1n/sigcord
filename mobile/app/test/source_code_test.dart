// About › Source code (source_code.dart): the AGPL's offer of the source.
// With a URL, About shows the licence and a Source code row with the URL;
// tapping it opens the browser, or copies the link when nothing opens it. With
// none (the default until the repository is public), there's no row, but
// the licence line stays.
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/emoji.dart' show showAbout;
import 'package:signal_guilds/source_code.dart';

Widget _app(String url) => MaterialApp(
      home: Scaffold(
        body: Builder(builder: (context) => TextButton(onPressed: () => showAbout(context, sourceUrl: url), child: const Text('About'))),
      ),
    );

void main() {
  testWidgets('About offers the source when there is a URL', (tester) async {
    final messenger = tester.binding.defaultBinaryMessenger;
    const files = MethodChannel('signal_guilds/files');
    final opened = <String>[];
    String? copied;
    // No browser here: openUrl says nothing opened it, so the link is copied.
    messenger.setMockMethodCallHandler(files, (call) async {
      if (call.method == 'openUrl') opened.add((call.arguments as Map)['url'] as String);
      return false;
    });
    messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
      if (call.method == 'Clipboard.setData') copied = (call.arguments as Map)['text'] as String?;
      return null;
    });
    addTearDown(() {
      messenger.setMockMethodCallHandler(files, null);
      messenger.setMockMethodCallHandler(SystemChannels.platform, null);
    });

    await tester.pumpWidget(_app('https://example.org/sigcord'));
    await tester.tap(find.text('About'));
    await tester.pumpAndSettle();
    expect(find.textContaining('GNU Affero General Public License'), findsOneWidget);
    expect(find.text('Source code'), findsOneWidget);
    expect(find.text('https://example.org/sigcord'), findsOneWidget);
    // Not Signal's, in full, with whose trademark it is.
    expect(find.textContaining("It isn't made, endorsed or supported by Signal."), findsOneWidget);
    expect(find.textContaining('Signal Technology Foundation'), findsOneWidget);

    await tester.tap(find.text('Source code'));
    await tester.pumpAndSettle();
    expect(opened, ['https://example.org/sigcord']);
    expect(copied, 'https://example.org/sigcord');
    expect(find.text('Link copied'), findsOneWidget);
  });

  testWidgets('no source row before the repository is public', (tester) async {
    await tester.pumpWidget(_app(''));
    await tester.tap(find.text('About'));
    await tester.pumpAndSettle();
    expect(find.textContaining('GNU Affero General Public License'), findsOneWidget);
    expect(find.text('Source code'), findsNothing);
  });

  test('the URL is empty or https', () {
    expect(sourceCodeUrl.isEmpty || sourceCodeUrl.startsWith('https://'), isTrue);
  });
}
