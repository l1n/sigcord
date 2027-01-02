// The bar over the box while we reply (reply_bar.dart): to whom and what on
// one line, in core's words, with the way out always in reach. What stands
// for the message is core's (guild-core's tests/it/spoilers.rs); here it's
// what the bar shows of it.
import 'dart:io';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/name_tag.dart' show NameTag;
import 'package:signal_guilds/pure.dart';
import 'package:signal_guilds/reply_bar.dart';
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/theme.dart';

class _Store extends Fake implements GuildStore {
  @override
  List<Json>? segmentsOf(String text) => [
        {'t': 'text', 'text': text}
      ];
}

void main() {
  final skip = Platform.environment['SG_FFI_HOST_LIB'] != null || File(Pure.hostLibrary).existsSync() ? null : 'no host build of guild-ffi';
  var cancelled = 0;
  setUp(() => cancelled = 0);

  Future<String> said(WidgetTester tester, Json msg, {double wide = 412, double text = 1, bool viewOnce = false}) async {
    tester.view.physicalSize = Size(wide, 600);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(MaterialApp(
      theme: buildTheme(),
      home: MediaQuery.withClampedTextScaling(
        minScaleFactor: text,
        maxScaleFactor: text,
        child: Scaffold(body: Column(children: [ReplyBar(store: _Store(), to: msg, viewOnce: viewOnce, onCancel: () => cancelled++)])),
      ),
    ));
    final line = find.descendant(of: find.byType(ReplyBar), matching: find.byType(RichText)).first;
    return tester.widget<RichText>(line).text.toPlainText(includePlaceholders: false);
  }

  testWidgets('it says to whom and what', (tester) async {
    expect(await said(tester, {'author_name': 'Ada', 'body': 'see you\nthere'}), 'Replying to Ada: see you there');
    expect(await said(tester, {'author_name': 'Ada', 'body': 'the butler did it', 'line': '■■■■ did it'}), 'Replying to Ada: ■■■■ did it');
    expect(find.bySemanticsLabel('Replying to Ada: spoiler did it'), findsOneWidget);
    expect(await said(tester, {'author_name': 'Ada', 'body': '', 'line': 'Photo'}), 'Replying to Ada: Photo');
    // A webhook's or a bridged post's own name, with its mark.
    final dee = {
      'author_name': 'Host',
      'webhook': 'Dee',
      'body': 'owls?',
      'tag': {'mark': 'discord', 'said': 'from Discord'}
    };
    expect(await said(tester, dee), 'Replying to Dee: owls?');
    expect(find.byType(NameTag), findsOneWidget);
  }, skip: skip != null);

  testWidgets('a picture to see once goes without the reply', (tester) async {
    expect(await said(tester, {'author_name': 'Ada', 'body': 'owls?'}, viewOnce: true), startsWith("View-once media can't be a reply."));
    expect(find.byKey(const ValueKey('no-reply')), findsOneWidget);
  }, skip: skip != null);

  testWidgets('however long, it is one line with its way out', (tester) async {
    final long = {'author_name': 'Maximiliane Featherstonehaugh-Cholmondeley', 'body': 'a word after another ' * 30};
    await said(tester, {'author_name': 'Ada', 'body': 'hi'}, wide: 320, text: 2);
    final one = tester.getSize(find.byType(ReplyBar)).height;
    await said(tester, long, wide: 320, text: 2);
    expect(tester.takeException(), isNull);
    expect(tester.getSize(find.byType(ReplyBar)).height, one);
    final out = tester.getRect(find.byTooltip('Cancel the reply'));
    expect(out.left >= 0 && out.right <= 320, isTrue, reason: '$out');
    await tester.tap(find.byTooltip('Cancel the reply'));
    expect(cancelled, 1);
  }, skip: skip != null);
}
