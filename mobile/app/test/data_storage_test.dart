// Data and storage (docs/design/storage-and-downloads.md) on the phone: a
// file that waits shows its size and a button and nothing is fetched until
// it's tapped (downloads.dart), the connection goes to core, a photo's
// quality goes with it, and the settings and Manage storage ask before
// anything goes (data_storage.dart). The session is a fake; the words are
// core's, through the host library.
import 'dart:async';
import 'dart:convert';
import 'dart:io';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/attachments.dart';
import 'package:signal_guilds/data_storage.dart';
import 'package:signal_guilds/downloads.dart';
import 'package:signal_guilds/native.dart' show Guild, NativeError;
import 'package:signal_guilds/staging.dart' show WaitingFiles;
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/theme.dart';

final _png = base64Decode('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==');

class _Guild extends Fake implements Guild {
  final calls = <(String, Json)>[];
  final comes = <String, bool>{};
  bool gone = false;
  Json limits = {'keep': 'forever', 'length': null};
  bool asks = false;

  @override
  Stream<Json> get changes => const Stream.empty();

  Iterable<Json> of(String method) => calls.where((c) => c.$1 == method).map((c) => c.$2);

  Json _pick(String title, List<(Object?, String)> choices, Object? on) => {
        'title': title,
        'note': '$title, noted',
        'value': choices.firstWhere((c) => c.$1 == on).$2,
        'choices': [for (final (id, label) in choices) {'id': id, 'label': label, 'on': id == on}],
      };

  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    calls.add((method, params));
    switch (method) {
      case 'file_comes':
        return comes[(params['attachment'] as Json)['id']] ?? true;
      case 'fetch_ahead':
        return null;
      case 'attachment':
        if (gone) throw NativeError('gone', text: 'It’s gone.');
        return base64Encode(_png);
      case 'data_settings':
        return {
          'title': 'Data and storage',
          'storage': 'Manage storage',
          'downloads_title': 'Media auto-download',
          'downloads': [
            {
              'connection': 'mobile',
              'label': 'When using mobile data',
              'value': 'Photos',
              'kinds': [
                {'id': 'photos', 'label': 'Photos', 'on': true},
                {'id': 'videos', 'label': 'Videos', 'on': of('set_auto_download').isNotEmpty},
              ],
            },
          ],
          'downloads_note': 'Noted.',
          'photos': _pick('Sent media quality', [('standard', 'Standard'), ('high', 'High')], 'standard'),
          'limits_title': 'Chat limits',
          'keep': _pick('Keep messages', [('forever', 'Forever'), ('year', '1 year')], limits['keep']),
          'length': _pick('Chat length limit', [(null, 'None'), (500, '500 messages')], limits['length']),
        };
      case 'chat_limits_ask':
        return asks ? {'title': 'Delete older messages?', 'body': 'Really.', 'action': 'Delete', 'danger': true} : null;
      case 'set_chat_limits':
        limits = params['limits'] as Json;
        return null;
      case 'storage_use':
        final some = of('delete_files').isEmpty;
        return {
          'bytes': some ? 3000 : 0,
          'total': '3 KB',
          'kinds': [
            {'id': 'photos', 'label': 'Photos', 'size': '2 KB', 'bytes': 2000, 'share': 0.66, 'opens': true, 'color': '#257de0', 'color_dark': '#338ced'},
            {'id': 'messages', 'label': 'Messages', 'size': '1 KB', 'bytes': 1000, 'share': 0.33, 'opens': false, 'color': '#6a4ce2', 'color_dark': '#9887ef'},
          ],
          'chats': [
            {'group': 'g1', 'title': '#general', 'files': '1 file', 'size': '2 KB', 'bytes': 2000},
          ],
          'free': null,
        };
      case 'storage_files':
        final some = of('delete_files').isEmpty;
        return {
          'line': '1 file, 2 KB',
          'items': [if (some) {'group': 'g1', 'author': 'ada', 'sent_at': 1700000000000, 'server': 's', 'thread': null, 'name': 'owl.png', 'size': 2000, 'from': 'Ada in #general', 'attachment': _photo('p1')}],
          'next': null,
        };
      case 'delete_files_ask':
        return {'title': 'Delete this file?', 'body': 'From this device only.', 'action': 'Delete', 'danger': true};
      case 'delete_files':
        return ['p1'];
    }
    return null;
  }
}

Json _photo(String id) => {'id': id, 'content_type': 'image/png', 'size': 2621440, 'width': 640, 'height': 480, 'file_name': 'owl.png', 'kind': 'picture'};
Json _msg(List<Json> files) => {'group': 'g1', 'author': 'ada', 'sent_at': 1700000000000, 'attachments': files};

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  final messenger = TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
  late Directory dir;
  setUp(() {
    dir = Directory.systemTemp.createTempSync('sg-data-storage-');
    PhotoQualityRow.setting.value = 'standard';
    messenger.setMockMethodCallHandler(const MethodChannel('signal_guilds/files'), (c) async => c.method == 'tempDir' ? dir.path : null);
  });
  tearDown(() {
    messenger.setMockMethodCallHandler(const MethodChannel('signal_guilds/files'), null);
    dir.deleteSync(recursive: true);
  });

  Future<(GuildStore, _Guild)> shown(WidgetTester tester, Widget Function(GuildStore) child) async {
    tester.view.physicalSize = const Size(1080, 2400);
    tester.view.devicePixelRatio = 2;
    addTearDown(tester.view.reset);
    final g = _Guild(), store = GuildStore(g);
    await tester.pumpWidget(MaterialApp(theme: buildTheme(), home: Scaffold(body: child(store))));
    return (store, g);
  }

  testWidgets('a photo that waits shows its size, and a tap fetches it', (tester) async {
    late _Guild g;
    late GuildStore store;
    final a = _photo('waits');
    (store, g) = await shown(tester, (_) => const SizedBox());
    g.comes['waits'] = false;
    await tester.pumpWidget(MaterialApp(theme: buildTheme(), home: Scaffold(body: Align(alignment: Alignment.topLeft, child: AttachmentView(store: store, a: a, msg: _msg([a]))))));
    await tester.pump();
    await tester.pump();
    expect(find.text('Download · 2.6 MB'), findsOneWidget);
    expect(g.of('attachment'), isEmpty, reason: 'nothing is fetched unasked');
    expect(g.of('file_comes').single['group'], 'g1');
    // It has the room the picture will.
    expect(tester.getSize(find.byType(WaitingPicture)).width, 320);

    await tester.tap(find.byKey(const ValueKey('download-waits')));
    await tester.pump();
    await tester.pump();
    expect(g.of('attachment').single['id'], 'waits');
    expect(find.byType(DownloadPill), findsNothing);
  });

  testWidgets('one that comes is drawn, and a setting that changes is asked about again', (tester) async {
    final (store, g) = await shown(tester, (_) => const SizedBox());
    g.comes['later'] = false;
    final a = _photo('later');
    await tester.pumpWidget(MaterialApp(theme: buildTheme(), home: Scaffold(body: AttachmentView(store: store, a: a, msg: _msg([a])))));
    await tester.pump();
    await tester.pump();
    expect(find.byType(DownloadPill), findsOneWidget);
    // On Wi-Fi now: core says so.
    g.comes['later'] = true;
    Downloads.of(store).changed();
    await tester.pump();
    await tester.pump();
    expect(find.byType(DownloadPill), findsNothing);
    expect(g.of('attachment').single['id'], 'later');
  });

  testWidgets('a file waits with a button on its tile; one that comes is fetched ahead', (tester) async {
    final (store, g) = await shown(tester, (_) => const SizedBox());
    Json pdf(String id) => {'id': id, 'content_type': 'application/pdf', 'size': 4096, 'file_name': '$id.pdf', 'kind': 'file'};
    g.comes['slow'] = false;
    await tester.pumpWidget(MaterialApp(
        theme: buildTheme(),
        home: Scaffold(body: Column(children: [for (final id in ['slow', 'quick']) AttachmentView(store: store, a: pdf(id), msg: _msg([pdf(id)]))]))));
    await tester.pump();
    await tester.pump();
    expect(g.of('fetch_ahead').single['attachment'], pdf('quick'));
    expect(find.byTooltip('Open'), findsOneWidget, reason: 'the one that’s here');
    // Gone from Signal's servers: said, and the button stays.
    g.gone = true;
    await tester.tap(find.byKey(const ValueKey('download-slow')));
    await tester.pump();
    await tester.pump();
    expect(store.notice, 'Couldn’t download slow.pdf');
    g.gone = false;
    await tester.tap(find.byKey(const ValueKey('download-slow')));
    await tester.pump();
    await tester.pump();
    expect(find.byTooltip('Open'), findsNWidgets(2));
  });

  testWidgets('the connection goes to core, then each change of it', (tester) async {
    const channel = MethodChannel('signal_guilds/connection');
    messenger.setMockMethodCallHandler(channel, (c) async => c.method == 'now' ? 'wifi' : null);
    addTearDown(() => messenger.setMockMethodCallHandler(channel, null));
    final g = _Guild();
    await Downloads.of(GuildStore(g)).start();
    expect(g.of('set_connection').single, {'on': 'wifi'});
    await messenger.handlePlatformMessage(channel.name, channel.codec.encodeMethodCall(const MethodCall('on', 'roaming')), (_) {});
    await tester.pump();
    expect(g.of('set_connection').last, {'on': 'roaming'});
  });

  testWidgets('a waiting photo’s quality is chosen, and goes with it', (tester) async {
    final photo = PickedFile(path: '/c/owl.jpg', name: 'owl.jpg', size: 9, mime: 'image/jpeg');
    final notes = PickedFile(path: '/c/notes.pdf', name: 'notes.pdf', size: 9, mime: 'application/pdf');
    final (store, g) = await shown(tester, (_) => Column(children: [WaitingFiles(files: [notes], onRemove: (_) {}), WaitingFiles(files: [photo, notes], onRemove: (_) {})]));
    expect(find.byKey(const ValueKey('photo-quality')), findsOneWidget, reason: 'only where there’s a photo');
    expect(PhotoQualityRow.picked([photo, notes]), isNull);
    await tester.tap(find.byKey(const ValueKey('quality-high')));
    await tester.pump();
    expect(PhotoQualityRow.picked([notes, photo]), 'high');
    expect(tester.widget<ChoiceChip>(find.byKey(const ValueKey('quality-high'))).selected, isTrue);
    store.channel = {'group': 'g1', 'kind': 'text'};
    await tester.runAsync(() => store.sendAttachments([photo], 'look'));
    expect(g.of('send_attachments').single, {'group': 'g1', 'paths': ['/c/owl.jpg'], 'caption': 'look', 'photos': 'high'});
  });

  testWidgets('one photo’s quality has the whole width', (tester) async {
    final photo = PickedFile(path: '/c/owl.jpg', name: 'owl.jpg', size: 9, mime: 'image/jpeg');
    // The test font is wider than a phone's: as 390 px is to a real one.
    await shown(tester, (_) => Align(alignment: Alignment.topLeft, child: SizedBox(width: 460, child: PendingAttachment(file: photo, onRemove: () {}, onViewOnce: (_) {}))));
    double middle(Finder f) => tester.getCenter(f).dy;
    final said = middle(find.descendant(of: find.byKey(const ValueKey('photo-quality')), matching: find.text('Media quality')));
    for (final q in ['standard', 'high']) {
      expect(middle(find.byKey(ValueKey('quality-$q'))), closeTo(said, 1), reason: '$q is on its line');
    }
  });

  testWidgets('the settings: a kind ticked, and a limit that deletes asks first', (tester) async {
    final (_, g) = await shown(tester, (store) => DataStorageScreen(store: store));
    await tester.pump();
    await tester.tap(find.byKey(const ValueKey('downloads-mobile')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('auto-videos')));
    await tester.pumpAndSettle();
    expect(g.of('set_auto_download').single, {'connection': 'mobile', 'kind': 'videos', 'on': true});
    expect(tester.widget<CheckboxListTile>(find.byKey(const ValueKey('auto-videos'))).value, isTrue);
    await tester.tapAt(const Offset(100, 40));
    await tester.pumpAndSettle();

    g.asks = true;
    for (final (button, set) in [('Cancel', 0), ('Delete', 1)]) {
      await tester.tap(find.byKey(const ValueKey('length')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('choice-1')));
      await tester.pumpAndSettle();
      expect(find.text('Delete older messages?'), findsOneWidget);
      await tester.tap(find.text(button));
      await tester.pumpAndSettle();
      expect(g.of('set_chat_limits').length, set);
    }
    expect(g.limits, {'keep': 'forever', 'length': 500});
    expect(find.text('500 messages'), findsOneWidget);
  });

  testWidgets('Manage storage: a file is looked at and deleted, copies too', (tester) async {
    final (store, g) = await shown(tester, (store) => ManageStorageScreen(store: store));
    final copy = File('${dir.path}/p1/owl.png')..createSync(recursive: true);
    await tester.pump();
    expect(find.text('3 KB'), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('kind-photos')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('file-p1')));
    await tester.pumpAndSettle();
    expect(find.text('Go to Message'), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('storage-delete')));
    await tester.pumpAndSettle();
    expect(find.text('Delete this file?'), findsOneWidget);
    expect(g.of('delete_files'), isEmpty, reason: 'asked first');
    await tester.tap(find.text('Delete').last);
    await tester.pumpAndSettle();
    // The copy goes by the real file system.
    await tester.runAsync(() async {
      for (var i = 0; i < 500 && copy.existsSync(); i++) {
        await Future<void>.delayed(const Duration(milliseconds: 10));
      }
    });
    expect(copy.existsSync(), isFalse);
    for (var i = 0; i < 20 && find.byType(StorageFilesScreen).evaluate().isNotEmpty; i++) {
      await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 10)));
      await tester.pump(const Duration(milliseconds: 100));
    }
    expect(Downloads.of(store).said({'id': 'p1'}), isFalse, reason: 'it waits to be asked for');
    await tester.pumpAndSettle();
    expect(g.of('delete_files').single['which'], {'ids': ['p1']});
    // Its list is empty, so it's left; nothing takes room any more.
    expect(find.text('Nothing here takes any space yet'), findsOneWidget);
  });
}
