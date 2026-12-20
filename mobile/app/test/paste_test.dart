// Pasting a picture into a text field (paste.dart): a keyboard's picture
// (Gboard's clipboard, a sticker) arrives as the engine's commitContent;
// a picture copied in another app comes from the platform's clipboard on
// the files channel, as Paste image in the field's menu or a hardware
// keyboard's paste. Each is saved as pasted-<time>.<ext> and staged.
import 'dart:convert';
import 'dart:io';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/attachments.dart' show PickedFile;
import 'package:signal_guilds/paste.dart';
import 'package:signal_guilds/theme.dart';

final _png = base64Decode('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==');

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  final messenger = TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
  const files = MethodChannel('signal_guilds/files');
  late Directory dir;
  late List<PickedFile> staged;
  late List<String> asked;
  late bool clipboardText;

  // One for the file: the app asks for its cache folder once.
  setUpAll(() => dir = Directory.systemTemp.createTempSync('sg-paste-'));
  tearDownAll(() => dir.deleteSync(recursive: true));

  setUp(() {
    staged = [];
    asked = [];
    clipboardText = false;
    ClipboardPictures.available.value = false;
    messenger.setMockMethodCallHandler(files, (call) async {
      asked.add(call.method);
      return switch (call.method) {
        'tempDir' => dir.path,
        'clipboardHasImage' => true,
        'clipboardImage' => {'mime': 'image/png', 'data': _png},
        _ => null,
      };
    });
    messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
      if (call.method == 'Clipboard.hasStrings') return {'value': clipboardText};
      if (call.method == 'Clipboard.getData') return clipboardText ? {'text': 'hello'} : null;
      return null;
    });
  });
  tearDown(() {
    messenger.setMockMethodCallHandler(files, null);
    messenger.setMockMethodCallHandler(SystemChannels.platform, null);
  });

  Future<TextEditingController> field(WidgetTester tester) async {
    final text = TextEditingController();
    await tester.pumpWidget(MaterialApp(
      theme: buildTheme(),
      home: Scaffold(
        body: Center(
          child: Actions(
            actions: {PasteTextIntent: PastePictureAction(staged.add)},
            child: TextField(
              controller: text,
              contentInsertionConfiguration: keyboardPictures(staged.add),
              contextMenuBuilder: (context, state) => pasteMenu(context, state, onPicture: staged.add),
            ),
          ),
        ),
      ),
    ));
    await tester.tap(find.byType(TextField));
    await tester.pump();
    return text;
  }

  /// Settle real I/O (writing the file) and then the frames it brings.
  Future<void> settle(WidgetTester tester) async {
    for (var i = 0; i < 5; i++) {
      await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 20)));
      await tester.pump();
    }
  }

  void expectStagedPng() {
    expect(staged, hasLength(1));
    final f = staged.single;
    expect(f.name, matches(RegExp(r'^pasted-\d{8}-\d{6}-\d{3}\.png$')));
    expect(f.mime, 'image/png');
    expect(f.size, _png.length);
    expect(File(f.path).readAsBytesSync(), _png);
  }

  testWidgets('a keyboard’s picture is staged, not typed', (tester) async {
    final text = await field(tester);
    // What the engine sends when Gboard commits content.
    final client = tester.testTextInput.log.lastWhere((c) => c.method == 'TextInput.setClient').arguments[0] as int;
    await tester.runAsync(() async {
      await messenger.handlePlatformMessage(
          'flutter/textinput',
          SystemChannels.textInput.codec.encodeMethodCall(MethodCall('TextInputClient.performAction', [
            client,
            'TextInputAction.commitContent',
            {'mimeType': 'image/png', 'uri': 'content://keyboard/1', 'data': _png.toList()},
          ])),
          (_) {});
    });
    await settle(tester);
    expectStagedPng();
    expect(text.text, isEmpty);
  });

  testWidgets('the menu offers Paste image when the clipboard holds a picture', (tester) async {
    await field(tester);
    await tester.longPress(find.byType(TextField));
    await tester.pumpAndSettle();
    expect(asked, contains('clipboardHasImage'), reason: 'asking reads nothing');
    expect(asked, isNot(contains('clipboardImage')));
    await tester.tap(find.text('Paste image'));
    await settle(tester);
    expectStagedPng();
    expect(find.text('Paste image'), findsNothing, reason: 'the menu closes');
  });

  testWidgets('Ctrl+V takes the picture when there’s no text, and text when there is', (tester) async {
    final text = await field(tester);
    await tester.runAsync(() async {
      await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
      await tester.sendKeyEvent(LogicalKeyboardKey.keyV);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    });
    await settle(tester);
    expectStagedPng();

    staged.clear();
    clipboardText = true;
    await tester.runAsync(() async {
      await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
      await tester.sendKeyEvent(LogicalKeyboardKey.keyV);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    });
    await settle(tester);
    expect(staged, isEmpty);
    expect(text.text, 'hello');
  });

  test('a picture keeps its type; a JPEG is .jpg; the name is the time', () async {
    final t = DateTime(2026, 12, 15, 19, 14, 2, 123);
    final png = await savePasted(_png, 'image/png', dir: dir.path, now: t);
    expect(png.name, 'pasted-20261215-191402-123.png');
    final jpg = await savePasted(Uint8List.fromList([0xff, 0xd8, 0xff]), 'image/jpg', dir: dir.path, now: t);
    expect((jpg.name, jpg.mime), ('pasted-20261215-191402-123.jpg', 'image/jpeg'));
  });
}
