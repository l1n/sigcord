// A file that Signal has deleted (docs/design/files-again.md) on the phone:
// its box says what core says, as big as the picture will be, so nothing
// moves when it comes; the button asks; the viewer and a file's tile say the
// same (files_again.dart). The session is a fake, whose words are core's.
import 'dart:async';
import 'dart:convert';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/attachments.dart';
import 'package:signal_guilds/data_storage.dart';
import 'package:signal_guilds/files_again.dart';
import 'package:signal_guilds/image_viewer.dart';
import 'package:signal_guilds/native.dart' show Guild, NativeError;
import 'package:signal_guilds/steady.dart';
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/theme.dart';

final _png = base64Decode('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==');
const _asking = {'text': 'Signal no longer has this. Asking members for it…', 'asking': true};
const _nobody = {'text': 'Nobody we asked still has this.', 'button': 'Ask Again', 'asking': false};

class _Guild extends Fake implements Guild {
  final calls = <(String, Json)>[];
  final news = StreamController<Json>.broadcast(sync: true);

  /// How it stands, once someone has tried to fetch it; null: it's here.
  Json? stands = _asking;
  bool found = false;
  bool share = true;

  @override
  Stream<Json> get changes => news.stream;

  Iterable<Json> of(String method) => calls.where((c) => c.$1 == method).map((c) => c.$2);

  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    calls.add((method, params));
    switch (method) {
      case 'file_comes':
        return true;
      case 'file_again':
        return found ? stands : null;
      case 'attachment' || 'play_file' || 'fetch_ahead':
        if (stands == null) return method == 'attachment' ? base64Encode(_png) : null;
        found = true;
        throw NativeError('gone', code: 'gone', text: 'Signal no longer has this.');
      case 'set_data_switch':
        share = params['on'] as bool;
        return null;
      case 'data_settings':
        Json pick(String t) => {'title': t, 'note': '', 'value': '', 'choices': const <Json>[]};
        return {
          'title': 'Data and storage', 'storage': 'Manage storage', 'downloads_title': 'Media auto-download', 'downloads': const <Json>[], 'downloads_note': 'Noted.',
          'switches': [{'id': 'share_files', 'label': 'Share files when a member asks', 'note': 'That uses your connection.', 'on': share}],
          'photos': pick('Sent media quality'), 'limits_title': 'Chat limits', 'keep': pick('Keep messages'), 'length': pick('Chat length limit'),
        };
    }
    return null;
  }

  void says(Json? now) {
    stands = now;
    news.add({'type': 'file', 'id': 'a1'});
  }
}

Json _file(String kind, String type, {int w = 0, int h = 0}) => {'id': 'a1', 'content_type': type, 'size': 262144, 'width': w, 'height': h, 'file_name': 'owl.${type.split('/').last}', 'kind': kind};
Json _msg(Json a) => {'group': 'g1', 'author': 'ada', 'sent_at': 1700000000000, 'attachments': [a]};

void main() {
  Future<(GuildStore, _Guild)> open(WidgetTester tester, Widget Function(GuildStore) child, {double text = 1}) async {
    tester.view.physicalSize = const Size(1080, 2400);
    tester.view.devicePixelRatio = 2.75;
    addTearDown(tester.view.reset);
    PictureSizes.forget();
    final g = _Guild(), store = GuildStore(g);
    await tester.pumpWidget(MaterialApp(
      theme: buildTheme(),
      builder: (context, w) => MediaQuery(data: MediaQuery.of(context).copyWith(textScaler: TextScaler.linear(text)), child: w!),
      home: Scaffold(body: child(store)),
    ));
    return (store, g);
  }

  Future<void> settle(WidgetTester tester) async {
    for (var i = 0; i < 5; i++) {
      await tester.pump(const Duration(milliseconds: 50));
    }
  }

  Widget message(GuildStore store, Json a) => ListView(children: [AttachmentView(store: store, a: a, msg: _msg(a)), const Text('the next message')]);

  for (final (w, h) in [(1600, 1200), (1200, 1600), (2400, 400)]) {
    testWidgets('a $w by $h photo is asked for, given up, asked for again, and comes, and nothing moves', (tester) async {
      final a = _file('picture', 'image/jpeg', w: w, h: h);
      late _Guild g;
      // The test font is twice as wide as a phone's, which matters in a strip.
      (_, g) = await open(tester, (s) => message(s, a), text: h < 800 ? 0.5 : 1);
      final next = tester.getTopLeft(find.text('the next message')).dy;
      Future<void> still(String when) async {
        await settle(tester);
        expect(tester.takeException(), isNull, reason: when);
        expect(tester.getTopLeft(find.text('the next message')).dy, closeTo(next, 0.5), reason: when);
      }

      await still('asked for');
      expect(find.text(_asking['text']! as String), findsOneWidget);
      expect(find.byKey(const ValueKey('ask-a1')), findsNothing, reason: 'there’s no more to press');
      g.says(_nobody);
      await still('nobody has it');
      expect(find.text(_nobody['text']! as String), findsOneWidget);
      await tester.tap(find.text('Ask Again'));
      expect(g.of('ask_for_file').single, {'id': 'a1'});
      g.says(_asking);
      await still('asked for again');
      expect(find.text('Ask Again'), findsNothing);
      final tried = g.of('attachment').length;
      g.says(null);
      await still('here');
      expect(find.byType(GoneFile), findsNothing);
      expect(g.of('attachment').length, tried + 1);
    });
  }

  testWidgets('a voice message and a file say so beside their names, in large text too', (tester) async {
    for (final a in [_file('voice', 'audio/aac'), _file('file', 'application/pdf')]) {
      final (_, g) = await open(tester, (s) => message(s, a), text: 2);
      if (a['kind'] == 'voice') {
        g.found = true;
        g.says(_asking);
      }
      await settle(tester);
      expect(find.text(attachmentName(a)), findsOneWidget);
      expect(find.text(_asking['text']! as String), findsOneWidget);
      g.says(_nobody);
      await settle(tester);
      expect(tester.takeException(), isNull);
      await tester.tap(find.text('Ask Again'));
      expect(g.of('ask_for_file'), hasLength(1));
      await tester.pumpWidget(const SizedBox());
    }
  });

  testWidgets('the viewer says so, and draws it once it’s here', (tester) async {
    final a = _file('picture', 'image/jpeg', w: 1600, h: 1200);
    final (_, g) = await open(tester, (s) => MediaViewer(items: [attachmentItem(s, a)]));
    await settle(tester);
    expect(find.byKey(const ValueKey('viewer-gone')), findsOneWidget);
    g.says(_nobody);
    await settle(tester);
    await tester.tap(find.text('Ask Again'));
    // Once it can't be the first tap of two, which zoom.
    await tester.pump(const Duration(milliseconds: 400));
    expect(g.of('ask_for_file'), hasLength(1));
    g.says(null);
    await settle(tester);
    expect(find.byKey(const ValueKey('viewer-gone')), findsNothing);
    expect(find.byKey(const ValueKey('viewer-picture-0')), findsOneWidget);
  });

  testWidgets('sharing can be put off in Data and storage', (tester) async {
    final (_, g) = await open(tester, (s) => DataStorageScreen(store: s));
    await settle(tester);
    final row = find.byKey(const ValueKey('switch-share_files'));
    expect(tester.widget<SwitchListTile>(row).value, isTrue);
    // As far from the note above it as from the heading below: the note is
    // about the downloads.
    final above = tester.getRect(row).top - tester.getRect(find.text('Noted.')).bottom;
    expect(above, moreOrLessEquals(tester.getRect(find.text('Sent media quality')).top - tester.getRect(row).bottom, epsilon: 0.5));
    await tester.tap(row);
    await settle(tester);
    expect(g.of('set_data_switch').single, {'which': 'share_files', 'on': false});
    expect(tester.widget<SwitchListTile>(row).value, isFalse);
  });
}
