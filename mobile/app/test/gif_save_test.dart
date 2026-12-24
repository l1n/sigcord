// Save to favourites in a message's sheet (gifs.dart; DESIGN.md, The
// message view): one for each GIF core's `save_gifs` names, as the
// computer stars each GIF, where the phone offered the first alone. The
// native library isn't loaded under `flutter test`, so core is a fake.

import 'dart:async';
import 'dart:typed_data';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/gifs.dart' show gifAttachmentIndex;
import 'package:signal_guilds/messages.dart' show MessageTile;
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/store.dart';
import 'package:signal_guilds/theme.dart';

const _at = 1765800000000;

class _Guild extends Fake implements Guild {
  final calls = <(String, Map<String, dynamic>)>[];
  @override
  Stream<Map<String, dynamic>> get changes => const Stream.empty();
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    calls.add((method, params));
    return null;
  }
}

/// Only what a message's row and sheet use.
class _TileStore extends Fake implements GuildStore {
  @override
  final _Guild guild = _Guild();
  @override
  Json? channel = {'group': 'g', 'kind': 'text', 'name': 'memes', 'can_send': true, 'can_react': true};
  @override
  String? get group => 'g';
  @override
  String? serverId = 's';
  @override
  int? actionsFor;
  @override
  List<Json> emoji = [];
  @override
  bool get isHome => false;
  @override
  List<Json> get allChannels => [channel!];
  @override
  DateTime? get timedOutUntil => null;
  @override
  List<Json> get memberList => const [];
  @override
  List<Json> attachmentsOf(Json msg) => ((msg['attachments'] as List?) ?? const []).cast<Json>();
  @override
  List<Json>? segmentsOf(String text) => null;
  @override
  Future<Uint8List?> avatarOf(String aci) async => null;
  @override
  Future<Uint8List?> attachmentBytes(Json a) async => null;
  @override
  bool can(String p) => false;
  @override
  Future<List<Json>> threads({String? group}) async => const [];
  @override
  Future<List<Json>> menuCommands(String kind) async => const [];
  @override
  void addListener(VoidCallback listener) {}
  @override
  void removeListener(VoidCallback listener) {}
  final notices = <String>[];
  @override
  void showNotice(String text) => notices.add(text);
  @override
  Future<void> run(Future<dynamic> Function() f) async {
    await f();
  }
}

/// Grace's post: a picture, two GIFs and a file, as files here (their
/// pictures aren't what's tested).
Json _post(List<int> saveGifs) => {
      'group': 'g',
      'author': 'grace',
      'author_name': 'Grace',
      'author_color': null,
      'is_me': false,
      'sent_at': _at,
      'body': 'owls at night',
      'source': 'owls at night',
      'spans': [
        {
          'segment': {'t': 'text', 'text': 'owls at night'}
        }
      ],
      'reactions': const <Json>[],
      'attachments': [
        for (final (i, t) in ['image/png', 'image/gif', 'text/plain', 'image/gif'].indexed)
          {'id': 'a$i', 'content_type': t, 'kind': 'file', 'size': 2048, 'file_name': 'f$i'}
      ],
      'actions': {'save_gifs': saveGifs},
      'grouped': false,
    };

void main() {
  testWidgets('each GIF core names may be saved, from the message’s sheet', (tester) async {
    tester.view.physicalSize = const Size(1080, 3200);
    tester.view.devicePixelRatio = 2;
    addTearDown(tester.view.reset);
    final store = _TileStore();
    Future<void> sheet(Json msg) async {
      await tester.pumpWidget(const SizedBox());
      await tester.pumpWidget(MaterialApp(
        theme: buildTheme(),
        home: Scaffold(body: ListView(children: [MessageTile(store: store, msg: msg, grouped: false, onEdit: (_) {})])),
      ));
      await tester.pump();
      await tester.longPress(find.textContaining('owls at night', findRichText: true));
      await tester.pumpAndSettle();
    }

    await sheet(_post([1, 3]));
    expect(find.text('Save GIF 1 to Favourites'), findsOneWidget);
    expect(find.text('Save GIF 2 to Favourites'), findsOneWidget);
    // The second: core's index 3, not the first GIF again.
    await tester.tap(find.text('Save GIF 2 to Favourites'));
    await tester.pumpAndSettle();
    expect(store.guild.calls.where((c) => c.$1 == 'save_gif').map((c) => c.$2['index']), [3]);
    expect(store.notices, ['Saved to your favourite GIFs.']);

    // One: worded as before.
    await sheet(_post([1]));
    expect(find.text('Save to Favourites'), findsOneWidget);
    expect(find.textContaining('Save GIF'), findsNothing);
    // None (view-once, still sending, or no GIF): no Save, whatever the files are.
    await sheet(_post([]));
    expect(find.textContaining('favourites'), findsNothing);
  });

  test('the first GIF that may be saved is core’s', () {
    expect(gifAttachmentIndex(_post([1, 3])), 1);
    expect(gifAttachmentIndex(_post([])), isNull);
    expect(gifAttachmentIndex({}), isNull);
  });
}
