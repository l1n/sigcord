// The video of a link's card (card_video.dart; docs/design/card-videos.md):
// in the still's place, by the same rules as a video sent by itself; ours
// on its way says so there; and whatever means it finds the card's row.
// The session and the native player are fakes; the words are core's.
import 'dart:convert';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/card_video.dart';
import 'package:signal_guilds/downloads.dart';
import 'package:signal_guilds/image_viewer.dart' show chatGallery;
import 'package:signal_guilds/jump.dart' show messageKey, rowOf;
import 'package:signal_guilds/native.dart' show Guild, NativeError;
import 'package:signal_guilds/player.dart';
import 'package:signal_guilds/rich.dart' show LinkPreviewCard;
import 'package:signal_guilds/steady.dart' show PictureBox;
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/theme.dart';

final _png = base64Decode('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==');

class _Guild extends Fake implements Guild {
  final calls = <(String, Json)>[];
  bool comes = true;

  /// What core says of a file that Signal has deleted.
  Json? again;

  @override
  Stream<Json> get changes => const Stream.empty();

  Iterable<Json> of(String method) => calls.where((c) => c.$1 == method).map((c) => c.$2);

  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    calls.add((method, params));
    return switch (method) {
      'file_comes' => comes,
      'attachment' => base64Encode(_png),
      'file_again' => again,
      'play_file' when again != null => throw NativeError('gone', code: 'gone', text: 'Signal no longer has this.'),
      'play_file' => '/data/play/${(params['attachment'] as Json)['id']}.mp4',
      _ => null,
    };
  }
}

const _link = 'https://fixupx.com/owls/status/21';
const Json _preview = {
  'url': _link,
  'title': 'Owls (@owls)',
  'display_title': 'Owls (@owls)',
  'host': 'fixupx.com',
  'description': 'They are back',
  'image': {'id': 'still', 'content_type': 'image/png', 'size': 70, 'width': 480, 'height': 270, 'kind': 'picture'},
};

Json _video({String id = 'v', bool gif = false, Json? sending}) => {
      'group': 'g1',
      'author': 'ada',
      'sent_at': 101,
      'body': '',
      'attachments': [
        {'id': id, 'content_type': 'video/mp4', 'size': 66174, 'file_name': 'x-owls-1a2b3c4d.mp4', 'gif': gif, 'kind': gif ? 'gif' : 'video'},
      ],
      if (sending != null) 'sending': sending,
    };

Json _message(Json video) => {
      'group': 'g1',
      'author': 'ada',
      'sent_at': 100,
      'body': _link,
      'attachments': <Json>[],
      'previews': [_preview],
      'card_video': video,
    };

void main() {
  late _Guild g;
  late GuildStore store;
  final played = <MethodCall>[];
  // What the player says the file is.
  var (width, height) = (480, 270);

  setUp(() {
    Videos.forget();
    (width, height) = (480, 270);
    played.clear();
    g = _Guild();
    store = GuildStore(g);
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger.setMockMethodCallHandler(NativePlayer.channel, (c) async {
      played.add(c);
      return switch (c.method) {
        'probe' => {'png': _png, 'width': width, 'height': height, 'duration_ms': 4000},
        'create' => 1,
        'state' => {'ready': true, 'failed': false, 'playing': true, 'ended': false, 'muted': true, 'position_ms': 100, 'duration_ms': 4000},
        _ => null,
      };
    });
  });
  tearDown(() => TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger.setMockMethodCallHandler(NativePlayer.channel, null));

  Future<void> show(WidgetTester tester, Json video, {Json preview = _preview}) async {
    await tester.pumpWidget(MaterialApp(
        theme: buildTheme(), home: Scaffold(body: Align(alignment: Alignment.topLeft, child: LinkPreviewCard(store: store, p: preview, video: video)))));
    for (var i = 0; i < 6; i++) {
      await tester.pump(const Duration(milliseconds: 100));
    }
  }

  testWidgets('it waits over the still, then it’s a video to play, in the same box', (tester) async {
    g.comes = false;
    await show(tester, _video());
    expect(find.byType(DownloadPill), findsOneWidget);
    expect(g.of('play_file'), isEmpty, reason: 'nothing is fetched unasked');
    expect(g.of('file_comes').single['group'], 'g1');
    final before = tester.getSize(find.byType(CardVideo));
    await tester.tap(find.byKey(const ValueKey('download-v')));
    for (var i = 0; i < 6; i++) {
      await tester.pump(const Duration(milliseconds: 100));
    }
    expect(find.byType(DownloadPill), findsNothing);
    expect(find.byType(InlineVideo), findsOneWidget);
    expect(find.text('0:04'), findsOneWidget);
    // Said by what the card is of, not by the file's name.
    expect(find.bySemanticsLabel('Video Owls (@owls), 0:04'), findsOneWidget);
    expect(tester.getSize(find.byType(CardVideo)), before);
    expect(played.where((c) => c.method == 'create'), isEmpty, reason: 'it plays when it’s tapped');
  });

  testWidgets('one that Signal has deleted says so over the still, and its button asks for it', (tester) async {
    await show(tester, _video(id: 'here'));
    final before = tester.getSize(find.byType(CardVideo));
    await tester.pumpWidget(const SizedBox());

    g.again = {'text': 'Nobody we asked still has this.', 'button': 'Ask Again', 'asking': false};
    await show(tester, _video(id: 'old'));
    expect(find.byKey(const ValueKey('card-gone-old')), findsOneWidget);
    expect(find.text('Nobody we asked still has this.'), findsOneWidget);
    expect(find.byType(DownloadPill), findsNothing, reason: 'it can’t be downloaded');
    expect(tester.getSize(find.byType(CardVideo)), before, reason: 'the card stays as it was');
    await tester.tap(find.text('Ask Again'));
    await tester.pump();
    expect(g.of('ask_for_file').single, {'id': 'old'});
  });

  testWidgets('a GIF loops in the card', (tester) async {
    await show(tester, _video(gif: true));
    final made = played.where((c) => c.method == 'create').single.arguments as Map;
    expect((made['loop'], made['muted'], made['play']), (true, true, true));
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('it’s never squeezed: without a still that says its shape, or with another, it has its own', (tester) async {
    (width, height) = (240, 240);
    final bare = {..._preview}..remove('image');
    for (final gif in [true, false]) {
      for (final (name, preview) in [('no still', bare), ('a wide still', _preview)]) {
        Videos.forget();
        await show(tester, _video(gif: gif), preview: preview);
        final box = tester.getSize(find.descendant(of: find.byType(CardVideo), matching: find.byType(PictureBox)));
        expect(box.width, closeTo(box.height, 0.5), reason: '$name, gif: $gif');
        await tester.pumpWidget(const SizedBox());
      }
    }
  });

  testWidgets('ours on its way, and one that failed, say so in the card', (tester) async {
    await show(tester, _video(id: 'sending:101:0', sending: {'stage': 'preparing', 'label': 'Adding the video…', 'video': true, 'can_cancel': true, 'offers': [{'does': 'cancel', 'label': 'Cancel'}]}));
    expect(find.text('Adding the video…'), findsOneWidget);
    expect(find.byType(InlineVideo), findsNothing);
    expect(g.of('play_file'), isEmpty);
    await tester.pumpWidget(const SizedBox());

    final failed = {..._video(id: 'sending:102:0', sending: {'stage': 'failed', 'label': "Couldn't add the video", 'video': true, 'error': 'no', 'offers': [{'does': 'retry', 'label': 'Retry'}, {'does': 'delete', 'label': 'Delete'}]}), 'sent_at': 102};
    await show(tester, failed);
    await tester.tap(find.text('Retry'));
    await tester.pump();
    expect(g.of('retry_send').single, {'group': 'g1', 'sent_at': 102});
  });

  test('what means the video finds the card’s row, and the viewer has it among the chat’s', () {
    final m = _message(_video()), other = {..._message(_video()), 'sent_at': 50}..remove('card_video');
    expect(rowOf('ada:101', [other, m]), messageKey(m));
    expect(rowOf('ada:100', [other, m]), 'ada:100');
    expect(rowOf('ada:102', [other, m]), isNull);
    store.messages = [other, m];
    final video = _video();
    final shown = chatGallery(store, (video['attachments'] as List).first as Json, msg: video);
    expect((shown.items.length, shown.index, shown.items.single.message?['sent_at']), (1, 0, 101));
    // One that hasn't gone isn't there to look at yet.
    store.messages = [_message(_video(sending: {'stage': 'uploading'}))];
    expect(withCardVideos(store.messages), hasLength(1));
  });
}
