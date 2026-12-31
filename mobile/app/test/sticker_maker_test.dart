// Create sticker pack. The native library isn't loaded under `flutter test`:
// core's commands are faked with the JSON they return (guild-ffi's
// sticker_maker.rs tests the real ones; core makes the pictures and runs
// the cut-out model, tested there and on the desktop).
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/sticker_maker.dart';
import 'package:signal_guilds/native.dart' show NativeError;

/// A 1×1 PNG, for the pictures core would make.
const dot = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==';

const labels = {
  'title': 'Title',
  'title_hint': 'Name your pack',
  'author': 'Author',
  'add': 'Add pictures',
  'empty': 'Add pictures to make stickers.',
  'pick_one': 'Choose a sticker to edit it.',
  'emoji': 'Emoji',
  'add_emoji': 'Add emoji',
  'frame': 'Frame',
  'zoom': 'Zoom',
  'across': 'Left ↔ right',
  'down': 'Up ↕ down',
  'cover': 'Cover',
  'set_cover': 'Make it the cover',
  'earlier': 'Move earlier',
  'later': 'Move later',
  'remove': 'Remove sticker',
  'light': 'On light',
  'dark': 'On dark',
  'publishing': 'Publishing…',
  'copy_link': 'Copy link',
  'copied': 'Link copied.',
  'view_pack': 'View pack',
  'servers': 'Add it to a server\'s stickers',
  'delete': 'Delete',
  'adding': 'Adding pictures…',
  'cutout_loading': 'Getting the background remover ready…',
  'cutout_working': 'Removing the background: this takes a few seconds…',
  'cutout_missing': 'The background remover is missing from this copy of the app.',
};

/// A fake core: one draft, kept as core would keep it.
class FakeCore {
  String title = '';
  final stickers = <Map<String, dynamic>>[];
  bool published = false;
  bool inServer = false;
  final calls = <(String, Map<String, dynamic>)>[];

  Map<String, dynamic> sticker(Map<String, dynamic> s, int i) {
    final emoji = s['emoji'] as List<String>;
    final cut = s['cut'] as bool;
    return {
      'id': s['id'],
      'number': i + 1,
      'emoji': emoji,
      'cover': i == 0,
      'animated': false,
      'width': 300,
      'height': 200,
      'edit': {
        'frame': {'kind': cut ? 'subject' : 'whole'},
        'padding': 0.0,
        'outline': false,
        'cutout': cut
      },
      'cutout': {'can': !published, 'on': cut, 'kept': cut, 'label': cut ? 'Undo remove background' : 'Remove background', 'note': null},
      'frames': [
        {'kind': 'whole', 'label': 'Whole picture', 'selected': !cut, 'enabled': true},
        {'kind': 'square', 'label': 'Crop square', 'selected': false, 'enabled': true},
        {'kind': 'subject', 'label': 'Fit the cut-out', 'selected': cut, 'enabled': cut},
      ],
      'padding_label': 'Space around: 0%',
      'outline_label': 'White outline',
      'problem': emoji.isEmpty ? 'Needs an emoji' : null,
      'can_move_up': i > 0,
      'can_move_down': i < stickers.length - 1,
    };
  }

  Map<String, dynamic> view() {
    final problems = [
      if (title.isEmpty) 'Give the pack a title.',
      if (stickers.isEmpty) 'Add at least one sticker.',
      for (var i = 0; i < stickers.length; i++)
        if ((stickers[i]['emoji'] as List).isEmpty) 'Sticker ${i + 1} needs an emoji.',
    ];
    return {
      'id': 'd1',
      'title': title,
      'author': 'Ada',
      'heading': title.isEmpty ? 'Untitled pack' : title,
      'stickers': [for (var i = 0; i < stickers.length; i++) sticker(stickers[i], i)],
      'count': '${stickers.length} of 200 stickers',
      'can_add': !published,
      'problems': published ? [] : problems,
      'can_publish': !published && problems.isEmpty,
      'publish_label': 'Publish to Signal',
      'published': published
          ? {'pack': {'pack_id': 'aa', 'pack_key': 'bb'}, 'link': 'https://signal.art/addstickers/#pack_id=aa&pack_key=bb', 'title': title, 'note': 'Published and added to your stickers.'}
          : null,
      'locked': published,
      'rules': 'Signal\'s rules: up to 200 stickers, each with an emoji.',
      'title_max': 64,
      'author_max': 64,
      'emoji_max': 3,
      'labels': labels,
    };
  }

  Future<dynamic> call(String m, [Map<String, dynamic> p = const {}]) async {
    calls.add((m, p));
    switch (m) {
      case 'maker_drafts':
        return {
          'heading': 'Create sticker pack',
          'note': 'Packs you make here are published to Signal.',
          'new_label': 'New pack',
          'empty': 'No packs yet.',
          'model_file': 'silueta.onnx',
          'drafts': [
            if (stickers.isNotEmpty || title.isNotEmpty)
              {
                'id': 'd1',
                'heading': view()['heading'],
                'line': '${stickers.length} stickers · ${published ? 'published' : 'draft'}',
                'cover': stickers.isEmpty ? null : stickers[0]['id'],
                'published': published,
                'updated_ms': 1,
                'delete': {'title': 'Delete Sticker Pack', 'body': 'Are you sure?', 'action': 'Delete', 'danger': true, 'reason': null},
              }
          ],
        };
      case 'maker_new':
      case 'maker_open':
        return view();
      case 'maker_add':
        stickers.add({'id': 's${stickers.length + 1}', 'emoji': <String>[], 'cut': false});
        return {'view': view(), 'failed': []};
      case 'maker_change':
        final c = p['change'] as Map<String, dynamic>;
        if (published) throw NativeError('locked', text: 'This pack is published: Signal\'s packs can\'t change.');
        switch (c['change']) {
          case 'title':
            title = c['title'] as String;
          case 'toggle_emoji':
            final s = stickers.firstWhere((s) => s['id'] == c['sticker']);
            final e = s['emoji'] as List<String>;
            e.contains(c['emoji']) ? e.remove(c['emoji']) : e.add(c['emoji'] as String);
          case 'cutout':
            stickers.firstWhere((s) => s['id'] == c['sticker'])['cut'] = c['on'];
        }
        return view();
      case 'maker_cutout_ready':
        return false;
      case 'maker_cutout':
        stickers.firstWhere((s) => s['id'] == p['sticker'])['cut'] = true;
        return view();
      case 'maker_preview':
        return dot;
      case 'maker_publish':
        published = true;
        return view();
      case 'maker_servers':
        return [
          {'id': 'srv', 'name': 'Night Owls', 'has_it': inServer, 'label': inServer ? 'In Night Owls' : 'Add to Night Owls'}
        ];
      case 'maker_add_to_server':
        inServer = true;
        return null;
      case 'maker_delete':
        stickers.clear();
        title = '';
        return null;
    }
    return null;
  }
}

void main() {
  testWidgets('a pack is made, an emoji picked, the background removed, and it is published', (tester) async {
    final core = FakeCore();
    var picks = 0;
    final asked = <String>[];
    final opened = <String>[];
    final host = MakerHost(
      call: core.call,
      callApart: core.call,
      pickPicture: () async => '/picked/owl-${picks++}.png',
      pickEmoji: (_) async => '🦉',
      model: (file) async => '/app/cutout/$file',
      confirm: (_, q) async {
        asked.add(q['title'] as String);
        return true;
      },
      openPack: (_, pack) async => opened.add(pack['pack_id'] as String),
    );
    await tester.pumpWidget(MaterialApp(home: StickerDraftsScreen(host: host)));
    await tester.pumpAndSettle();
    expect(find.text('Create sticker pack'), findsOneWidget);
    expect(find.text('No packs yet.'), findsOneWidget);

    // New pack: what's missing, in core's words, and Publish waits.
    await tester.tap(find.byKey(const ValueKey('maker new')));
    await tester.pumpAndSettle();
    expect(find.text('Untitled pack'), findsOneWidget);
    expect(find.text('Give the pack a title.'), findsOneWidget);
    expect(tester.widget<FilledButton>(find.byKey(const ValueKey('maker publish'))).onPressed, isNull);

    await tester.enterText(find.byKey(const ValueKey('maker title')), 'Night Birds');
    await tester.tap(find.byKey(const ValueKey('maker add')));
    await tester.pumpAndSettle();
    expect(core.calls.where((c) => c.$1 == 'maker_add').single.$2['paths'], ['/picked/owl-0.png']);
    expect(find.text('Sticker 1 needs an emoji.'), findsOneWidget);
    expect(find.text('1 of 200 stickers'), findsOneWidget);

    // The sticker: its emoji from the picker, then Remove background.
    await tester.tap(find.byKey(const ValueKey('maker tile s1')));
    await tester.pumpAndSettle();
    expect(find.text('On light'), findsOneWidget);
    expect(find.text('On dark'), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('maker add emoji')));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('maker emoji 🦉')), findsOneWidget);
    expect(find.text('Needs an emoji'), findsNothing);

    await tester.tap(find.text('Remove background'));
    await tester.pumpAndSettle();
    final cut = core.calls.where((c) => c.$1 == 'maker_cutout').single.$2;
    expect((cut['sticker'], cut['model']), ('s1', '/app/cutout/silueta.onnx'));
    expect(find.text('Undo remove background'), findsOneWidget);
    // Undo needs no model: a change, kept mask.
    await tester.tap(find.text('Undo remove background'));
    await tester.pumpAndSettle();
    expect(core.calls.lastWhere((c) => c.$1 == 'maker_change').$2['change'], {'change': 'cutout', 'sticker': 's1', 'on': false});
    expect(find.text('Remove background'), findsOneWidget);

    // Back to the pack: ready, published, the link and the server.
    await tester.pageBack();
    await tester.pumpAndSettle();
    expect(find.text('Sticker 1 needs an emoji.'), findsNothing);
    await tester.tap(find.byKey(const ValueKey('maker publish')));
    await tester.pumpAndSettle();
    expect(opened, ['aa'], reason: 'the new pack opens in the pack view');
    await tester.tap(find.byKey(const ValueKey('maker view pack')));
    await tester.pumpAndSettle();
    expect(opened, ['aa', 'aa']);
    expect(find.text('https://signal.art/addstickers/#pack_id=aa&pack_key=bb'), findsOneWidget);
    expect(find.text('Published and added to your stickers.'), findsOneWidget);
    expect(find.byKey(const ValueKey('maker add')), findsNothing, reason: 'a published pack takes no more');
    await tester.ensureVisible(find.byKey(const ValueKey('maker server srv')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('maker server srv')));
    await tester.pumpAndSettle();
    expect(core.calls.any((c) => c.$1 == 'maker_add_to_server' && c.$2['server'] == 'srv'), isTrue);
    expect(find.text('In Night Owls'), findsOneWidget);

    // The list has it, published.
    await tester.pageBack();
    await tester.pumpAndSettle();
    expect(find.text('Night Birds'), findsOneWidget);
    expect(find.text('1 stickers · published'), findsOneWidget);

    // Delete asks core's question first.
    await tester.tap(find.byKey(const ValueKey('maker delete d1')));
    await tester.pumpAndSettle();
    expect(asked, ['Delete Sticker Pack']);
    expect(find.text('No packs yet.'), findsOneWidget);
  });

  testWidgets('a picture that couldn\'t be picked says why', (tester) async {
    final core = FakeCore();
    final host = MakerHost(call: core.call, callApart: core.call, pickPicture: () async => throw 'No room for the copy', pickEmoji: (_) async => null, model: (_) async => null, confirm: (_, __) async => false, openPack: (_, __) async {});
    await tester.pumpWidget(MaterialApp(home: StickerPackScreen(host: host, draft: 'd1', modelFile: 'silueta.onnx')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('maker add')));
    await tester.pumpAndSettle();
    expect(find.text('No room for the copy'), findsOneWidget);
    expect(core.calls.any((c) => c.$1 == 'maker_add'), isFalse);
  });

  testWidgets('without the model, Remove background says so', (tester) async {
    final core = FakeCore()..stickers.add({'id': 's1', 'emoji': <String>['⭐'], 'cut': false});
    final host = MakerHost(call: core.call, callApart: core.call, pickPicture: () async => null, pickEmoji: (_) async => null, model: (_) async => null, confirm: (_, __) async => false, openPack: (_, __) async {});
    await tester.pumpWidget(MaterialApp(home: StickerPackScreen(host: host, draft: 'd1', modelFile: 'silueta.onnx')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('maker tile s1')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Remove background'));
    await tester.pumpAndSettle();
    expect(find.text('The background remover is missing from this copy of the app.'), findsOneWidget);
    expect(core.calls.any((c) => c.$1 == 'maker_cutout'), isFalse);
  });
}
