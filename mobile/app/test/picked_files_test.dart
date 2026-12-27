// What's picked waits as our own copy, in a folder core is told of
// (guild-core's client/picked.rs). Above the composer it's there to show
// and to send, again after a refusal, until core takes it with its
// message; then it's gone from there. It used to stay for good, with where
// the photo was taken in it. The sends are core's own, on its demo
// (core_demo.dart); the rest of the session is a fake.
import 'dart:async';
import 'dart:convert';
import 'dart:io';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/attachments.dart' show NativeFiles, PickedFile;
import 'package:signal_guilds/messages.dart' show ChannelView;
import 'package:signal_guilds/native.dart' show Guild, NativeError;
import 'package:signal_guilds/paste.dart' show savePasted;
import 'package:signal_guilds/share_in.dart' show ShareDraft;
import 'package:signal_guilds/staging.dart' show WaitingFiles;
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/theme.dart';

import 'core_demo.dart';
import 'pump_until.dart';

final _png = base64Decode('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==');

class _Guild extends Fake implements Guild {
  _Guild(this.core);
  final CoreDemo core;
  final _changes = StreamController<Json>.broadcast();

  @override
  Stream<Json> get changes => _changes.stream;
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    if (!method.startsWith('send_')) {
      return switch (method) {
        'messages' || 'follow_targets' || 'threads' || 'thread_messages' => <dynamic>[],
        _ => null,
      };
    }
    try {
      return core.call(method, params);
    } on StateError catch (e) {
      throw NativeError(e.message);
    }
  }
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  final messenger = TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
  const channel = MethodChannel('signal_guilds/files');
  late Directory dir, out;
  late CoreDemo core;
  var n = 0;

  /// A file picked as [name]: copied into a folder of its own, as both
  /// phones do.
  PickedFile pick(String name, {String mime = 'image/png'}) {
    final f = File('${out.path}/${n++}/$name')
      ..createSync(recursive: true)
      ..writeAsBytesSync(_png);
    return PickedFile(path: f.path, name: name, size: _png.length, mime: mime);
  }

  int left() => out.listSync().length;

  setUpAll(() {
    dir = Directory.systemTemp.createTempSync('sg-picked-files-');
    out = Directory('${dir.path}/outgoing')..createSync();
    core = CoreDemo.start({'picked_dir': out.path});
  });
  tearDownAll(() {
    core.stop();
    dir.deleteSync(recursive: true);
  });
  setUp(() => messenger.setMockMethodCallHandler(
      channel,
      (call) async => switch (call.method) {
            'tempDir' => dir.path,
            'outgoingDir' => out.path,
            _ => null,
          }));
  tearDown(() => messenger.setMockMethodCallHandler(channel, null));

  Json general() => {'group': core.channel('general'), 'name': 'general', 'kind': 'text', 'can_send': true, 'joined': true};

  testWidgets('refused, they wait again, there to show and to send; taken, they are gone', (tester) async {
    tester.view.physicalSize = const Size(1080, 2400);
    tester.view.devicePixelRatio = 2;
    addTearDown(tester.view.reset);
    final files = [pick('owl.png'), pick('notes.txt', mime: 'text/plain'), pick('fox.png')];
    final ch = general();
    final store = GuildStore(_Guild(core));
    await tester.runAsync(() => store.selectChannel(ch));
    store.shareDraft = ShareDraft(group: ch['group'] as String, text: 'from the roof', files: files);
    await tester.pumpWidget(MaterialApp(
      theme: buildTheme(),
      home: Scaffold(body: ListenableBuilder(listenable: store, builder: (_, __) => ChannelView(store: store))),
    ));
    await tester.pump();
    List<String> waiting() => [for (final f in tester.widgetList<WaitingFiles>(find.byType(WaitingFiles)).expand((w) => w.files)) f.name];
    final send = find.widgetWithIcon(IconButton, Icons.send_rounded);

    // The system may clear a cache at any time: core can't read one of
    // them, so it takes none.
    File(files[1].path).deleteSync();
    await tester.tap(send);
    await tester.pump();
    expect(waiting(), ['owl.png', 'notes.txt', 'fox.png']);
    expect(tester.widget<TextField>(find.byType(TextField)).controller!.text, 'from the roof');
    expect([for (final f in files) File(f.path).existsSync()], [true, false, true]);

    // Without that one, the others go, and leave nothing behind.
    await tester.tap(find.descendant(of: find.byKey(const ValueKey('waiting-file-1')), matching: find.byIcon(Icons.close)));
    await tester.pump();
    File(files[1].path).parent.deleteSync();
    expect(left(), 2);
    await tester.tap(send);
    await tester.pump();
    expect(find.byType(WaitingFiles), findsNothing);
    await pumpUntil(tester, () => left() == 0, 'the picked files to go with their messages');
    final ours = [
      for (final m in (core.call('messages', {'group': ch['group'], 'limit': 20}) as List).cast<Json>())
        if (m['is_me'] == true && (m['attachments'] as List).isNotEmpty) m,
    ];
    expect([for (final m in ours) m['body']], ['from the roof', '']);
    await tester.pumpWidget(const SizedBox());
  });

  // Core tells a photo by its file's ending, which a picked one may lack:
  // it's given one to go, and put back it had a path to nothing.
  test('a view-once that’s refused is still under its own name', () async {
    final store = GuildStore(_Guild(core));
    final photo = pick('IMG_0001');
    final id = [
      for (final c in (core.call('channels', {'server': core.server}) as Map)['categories'] as List)
        for (final ch in c['channels'] as List)
          if (ch['name'] == 'general') ch['id'] as String,
    ].single;
    core.call('edit_channel', {'server': core.server, 'channel': id, 'age_restricted': true});
    await store.selectChannel(general());
    expect(await store.sendViewOnce(photo), isFalse, reason: 'we haven’t said we’re old enough');
    expect(File(photo.path).existsSync(), isTrue);
    core.call('confirm_age');
    expect(await store.sendViewOnce(photo), isTrue);
    final waited = Stopwatch()..start();
    while (left() > 0) {
      expect(waited.elapsed, lessThan(const Duration(seconds: 10)), reason: 'it goes with its message');
      await Future<void>.delayed(const Duration(milliseconds: 5));
    }
  });

  test('a pasted picture waits there too, and core is told where that is', () async {
    final f = await savePasted(_png, 'image/png');
    expect(File(f.path).parent.path, out.path);
    expect(await NativeFiles.picks(), {'picked_dir': out.path, 'pasted_before': dir.path}, reason: 'Android: its picker leaves no copies');
    messenger.setMockMethodCallHandler(channel, (call) async => call.method == 'pickerDir' ? '${dir.path}/app.sigcord-Inbox' : out.path);
    expect((await NativeFiles.picks())['picker_dir'], '${dir.path}/app.sigcord-Inbox');
    File(f.path).deleteSync();
  });
}
