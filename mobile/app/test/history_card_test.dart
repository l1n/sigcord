// The card for older messages coming in (lib/history_card.dart): what core
// says, drawn; still there on opening, and gone when core says so. Light
// and dark, and at large text sizes on a small phone. Its words are core's
// and tested there.

import 'dart:async';
import 'dart:io';
import 'dart:ui' as ui;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/appearance.dart';
import 'package:signal_guilds/history_card.dart';
import 'package:signal_guilds/theme.dart';

Map<String, dynamic> _card(String title, String detail, {double? fraction, bool busy = false, String? percent, bool failed = false, List<List<String>> buttons = const []}) => {
      'title': title,
      'detail': detail,
      'fraction': fraction,
      'busy': busy,
      'percent': percent,
      'spoken': 'Spoken: $title',
      'failed': failed,
      'buttons': [
        for (final b in buttons) {'do': b[0], 'label': b[1]},
      ],
    };

final downloading = _card('Downloading your older messages', '41.9 MB of 100 MB.', fraction: 0.41, percent: '41%');
final waiting = _card('Waiting for your phone', 'It is getting your messages ready. Keep Signal open on it.', busy: true);
final failed = _card('Couldn’t get your older messages', 'Your phone’s copy is gone. To get them, link again and choose Transfer on your phone.',
    failed: true, buttons: [['link_again', 'Link Again'], ['import_backup', 'Import Backup'], ['dismiss', 'Dismiss']]);

void main() {
  late StreamController<Map<String, dynamic>> changes;
  late List<String> calls;
  Map<String, dynamic>? card;
  var linked = 0;
  var imports = 0;

  Future<void> open(WidgetTester t, {String theme = 'ash', double text = 1}) async {
    changes = StreamController.broadcast(sync: true);
    calls = [];
    linked = 0;
    imports = 0;
    Appearance.instance.choose(theme);
    addTearDown(() => Appearance.instance.load(null));
    t.view.physicalSize = const Size(360, 640);
    t.view.devicePixelRatio = 1;
    addTearDown(t.view.reset);
    await t.pumpWidget(MaterialApp(
      debugShowCheckedModeBanner: false,
      theme: buildTheme(theme == 'light' ? lightPalette : ashPalette),
      builder: (c, child) => MediaQuery(data: MediaQuery.of(c).copyWith(textScaler: TextScaler.linear(text)), child: child!),
      home: RepaintBoundary(
        key: const ValueKey('picture'),
        child: Scaffold(
          backgroundColor: Palette.rail,
          body: Column(children: [
            HistoryCard(
              call: (m, [args = const {}]) async {
                calls.add(m);
                if (m == 'history_card') return card;
                if (m == 'history_card_dismiss') {
                  card = null;
                  changes.add({'type': 'history_card'});
                }
                if (m == 'link_again_ask') return {'title': 'Link again?', 'body': 'What happens.', 'action': 'Go', 'danger': false};
                return null;
              },
              changes: changes.stream,
              onImport: () => imports++,
              onLinkAgain: () async => linked++,
            ),
            const Expanded(child: SizedBox()),
          ]),
        ),
      ),
    ));
    await t.pump();
  }

  /// With SG_PICTURES a folder: what's drawn, to look at.
  Future<void> picture(WidgetTester t, String name) async {
    final dir = Platform.environment['SG_PICTURES'];
    if (dir == null) return;
    await t.runAsync(() async {
      final b = t.renderObject<RenderRepaintBoundary>(find.byKey(const ValueKey('picture')));
      final image = await b.toImage(pixelRatio: 2);
      final png = await image.toByteData(format: ui.ImageByteFormat.png);
      File('$dir/$name.png').writeAsBytesSync(png!.buffer.asUint8List());
    });
  }

  setUpAll(() async {
    // Real letters for the pictures.
    final font = Platform.environment['SG_PICTURES_FONT'];
    if (font == null) return;
    await (FontLoader('Roboto')..addFont(Future.value(ByteData.sublistView(File(font).readAsBytesSync())))).load();
  });

  for (final theme in ['ash', 'light']) {
    for (final text in [1.0, 3.0]) {
      testWidgets('$theme, text x$text: every state fits, and its buttons are reached', (t) async {
        for (final (name, c) in [('downloading', downloading), ('waiting', waiting), ('failed', failed)]) {
          card = c;
          await open(t, theme: theme, text: text);
          expect(t.takeException(), isNull);
          expect(find.text(c['title'] as String), findsOneWidget);
          // The scroll thumb fades in.
          await t.pump(const Duration(seconds: 1));
          await picture(t, '$name-$theme-x$text');
          await t.pumpWidget(const SizedBox());
        }
        card = failed;
        await open(t, theme: theme, text: text);
        expect(find.text('Link Again').hitTestable(), findsOneWidget, reason: 'in sight without scrolling');
        await t.ensureVisible(find.text('Dismiss'));
        await t.tap(find.text('Dismiss'));
        await t.pump();
        await t.pump();
        expect(find.text(failed['title'] as String), findsNothing);
        expect(calls, contains('history_card_dismiss'));
      });
    }
  }

  testWidgets('a backup is imported from it, and stopped', (t) async {
    card = failed;
    await open(t);
    await t.tap(find.text('Import Backup'));
    await t.pump();
    expect((imports, calls.contains('history_card_dismiss')), (1, false));
    card = _card('Adding', 'From your backup.', fraction: 0.4, percent: '40%', buttons: [['stop_import', 'Stop']]);
    await t.pumpWidget(const SizedBox());
    await open(t);
    await t.tap(find.text('Stop'));
    await t.pump();
    expect(calls, contains('stop_import'));
    expect(calls, isNot(contains('history_card_dismiss')));
  });

  testWidgets('large text with the keyboard up still fits', (t) async {
    card = failed;
    await open(t, text: 3);
    t.view.viewInsets = const FakeViewPadding(bottom: 300);
    await t.pump();
    expect(t.takeException(), isNull);
    await t.ensureVisible(find.text('Dismiss'));
    expect(find.text('Dismiss').hitTestable(), findsOneWidget);
  });

  testWidgets('there on opening, follows the changes, and goes', (t) async {
    card = waiting;
    await open(t);
    expect(find.text('Waiting for your phone'), findsOneWidget);
    expect(t.widget<LinearProgressIndicator>(find.byType(LinearProgressIndicator)).value, isNull);
    card = downloading;
    changes.add({'type': 'messages'});
    await t.pump();
    expect(find.text('41%'), findsNothing, reason: 'not told about the card');
    changes.add({'type': 'history_card'});
    await t.pump();
    await t.pump();
    expect(find.text('41%'), findsOneWidget);
    expect(t.widget<LinearProgressIndicator>(find.byType(LinearProgressIndicator)).value, 0.41);
    card = null;
    changes.add({'type': 'history_card'});
    await t.pump();
    await t.pump();
    expect(find.byType(LinearProgressIndicator), findsNothing);
  });

  testWidgets('a screen reader hears core’s one line, and it is live', (t) async {
    final handle = t.ensureSemantics();
    card = downloading;
    await open(t);
    expect(t.getSemantics(find.bySemanticsLabel('Spoken: Downloading your older messages')), isSemantics(isLiveRegion: true));
    expect(find.bySemanticsLabel('41%'), findsNothing);
    handle.dispose();
  });

  testWidgets('Link Again asks first', (t) async {
    card = failed;
    await open(t);
    await t.tap(find.text('Link Again'));
    await t.pumpAndSettle();
    expect(find.text('What happens.'), findsOneWidget);
    await t.tap(find.text('Cancel'));
    await t.pumpAndSettle();
    expect((calls.contains('link_again'), linked), (false, 0));
    await t.tap(find.text('Link Again'));
    await t.pumpAndSettle();
    await t.tap(find.text('Go'));
    await t.pumpAndSettle();
    expect((calls.contains('link_again'), linked), (true, 1));
  });
}
