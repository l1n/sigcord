// The composer's picked mentions (mention_field.dart) as someone types in
// a real text field: each stays a range of the text naming one ACI, moves
// as text is typed or pasted before it, goes whole when deleted into, and
// becomes plain text when typed into. A name typed again by hand is never
// a mention, and two people who share a name keep their own.
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/mention_field.dart';
import 'package:signal_guilds/pure.dart';
import 'package:signal_guilds/theme.dart';

const ada = 'a0000000-0000-4000-8000-000000000001';
const sam1 = '50000000-0000-4000-8000-000000000001';
const sam2 = '50000000-0000-4000-8000-000000000002';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  final messenger = TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
  String? clipboard;

  setUp(() {
    clipboard = null;
    messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
      if (call.method == 'Clipboard.hasStrings') return {'value': clipboard != null};
      if (call.method == 'Clipboard.getData') return clipboard == null ? null : {'text': clipboard};
      return null;
    });
  });
  tearDown(() => messenger.setMockMethodCallHandler(SystemChannels.platform, null));

  Future<MentionController> field(WidgetTester tester) async {
    final text = MentionController();
    await tester.pumpWidget(MaterialApp(theme: buildTheme(), home: Scaffold(body: TextField(controller: text))));
    await tester.showKeyboard(find.byType(TextField));
    await tester.pump();
    return text;
  }

  /// Type [s] at the cursor, as a keyboard does.
  Future<void> type(WidgetTester tester, MentionController text, String s) async {
    final v = text.value;
    final at = v.selection.isValid ? v.selection.baseOffset : v.text.length;
    tester.testTextInput.updateEditingValue(TextEditingValue(text: v.text.replaceRange(at, at, s), selection: TextSelection.collapsed(offset: at + s.length)));
    await tester.pump();
  }

  Future<void> cursorAt(WidgetTester tester, MentionController text, int at) async {
    tester.testTextInput.updateEditingValue(text.value.copyWith(selection: TextSelection.collapsed(offset: at)));
    await tester.pump();
  }

  Future<void> backspace(WidgetTester tester) async {
    await tester.sendKeyEvent(LogicalKeyboardKey.backspace);
    await tester.pump();
  }

  /// The @query at [cursor], asked of core as the composer asks.
  ({int at, String query})? queryAt(MentionController text, int cursor) => Pure.mentionQueryAt(text.text, cursor, [for (final m in text.mentions) m.toJson()]);

  /// Type "@Ad" and pick Ada from the list, as the composer does.
  Future<void> pickAda(WidgetTester tester, MentionController text) async {
    await type(tester, text, '@Ad');
    final (at: start, query: q) = queryAt(text, text.selection.baseOffset)!;
    expect(q, 'Ad');
    text.insertMention(start, start + 1 + q.length, 'Ada', ada);
    await tester.pump();
  }

  testWidgets('typing @ starts a query; picking puts in a mention and a space', (tester) async {
    final text = await field(tester);
    await type(tester, text, 'hi @');
    expect(queryAt(text, text.selection.baseOffset), (at: 3, query: ''));
    await type(tester, text, 'Ad');
    expect(queryAt(text, text.selection.baseOffset), (at: 3, query: 'Ad'));
    text.insertMention(3, 6, 'Ada', ada);
    await tester.pump();
    expect(text.text, 'hi @Ada ');
    expect(text.mentions, [const PickedMention(3, 7, ada)]);
    expect(text.selection.baseOffset, 8);
    // Right after a picked mention is no query.
    expect(queryAt(text, 7), isNull);
    // "me@example" isn't one either.
    expect(Pure.mentionQueryAt('me@ex', 5, const []), isNull);
  });

  testWidgets('"@Adam" typed by hand after picking @Ada stays text', (tester) async {
    final text = await field(tester);
    await pickAda(tester, text);
    await type(tester, text, 'hi @Adam');
    expect(text.text, '@Ada hi @Adam');
    expect(text.mentions, [const PickedMention(0, 4, ada)]);
    expect(text.mentions.map((m) => m.toJson()), [
      {'start': 0, 'len': 4, 'aci': ada}
    ]);
  });

  testWidgets('two people of one name keep their own', (tester) async {
    final text = await field(tester);
    await type(tester, text, '@Sa');
    text.insertMention(0, 3, 'Sam', sam1);
    await type(tester, text, 'and @Sa');
    text.insertMention(9, 12, 'Sam', sam2);
    await tester.pump();
    expect(text.text, '@Sam and @Sam ');
    expect(text.mentions, [const PickedMention(0, 4, sam1), const PickedMention(9, 13, sam2)]);
  });

  testWidgets('editing around a mention moves it with the text', (tester) async {
    final text = await field(tester);
    await type(tester, text, 'hi ');
    await pickAda(tester, text);
    await type(tester, text, 'look');
    // Before it: it moves along.
    await cursorAt(tester, text, 0);
    await type(tester, text, 'oh ');
    expect(text.text, 'oh hi @Ada look');
    expect(text.mentions, [const PickedMention(6, 10, ada)]);
    // Right after it, with no space: still the mention, then the letters.
    await cursorAt(tester, text, 10);
    await type(tester, text, '!');
    expect(text.text, 'oh hi @Ada! look');
    expect(text.mentions, [const PickedMention(6, 10, ada)]);
    // Deleting before it moves it back.
    await cursorAt(tester, text, 3);
    await backspace(tester);
    expect(text.text, 'ohhi @Ada! look');
    expect(text.mentions, [const PickedMention(5, 9, ada)]);
  });

  testWidgets('deleting into a mention takes all of it', (tester) async {
    final text = await field(tester);
    await type(tester, text, 'hi ');
    await pickAda(tester, text);
    await type(tester, text, 'x');
    expect(text.text, 'hi @Ada x');
    // The space, then the mention's last letter: it goes whole.
    await cursorAt(tester, text, 8);
    await backspace(tester);
    expect(text.text, 'hi @Adax');
    expect(text.mentions, [const PickedMention(3, 7, ada)]);
    await cursorAt(tester, text, 7);
    await backspace(tester);
    expect(text.text, 'hi x');
    expect(text.mentions, isEmpty);
    expect(text.selection.baseOffset, 3);
  });

  testWidgets('backspacing the last of equal letters right after a mention takes the mention', (tester) async {
    final text = await field(tester);
    await pickAda(tester, text);
    // "@Ada" then "a": the cursor between them says the "a" deleted is
    // the mention's, though the text alone can't tell.
    await cursorAt(tester, text, 5);
    await backspace(tester);
    await type(tester, text, 'a');
    expect(text.text, '@Adaa');
    expect(text.mentions, [const PickedMention(0, 4, ada)]);
    await cursorAt(tester, text, 4);
    await backspace(tester);
    expect(text.text, 'a');
    expect(text.mentions, isEmpty);
  });

  testWidgets('typing inside a mention leaves it as text', (tester) async {
    final text = await field(tester);
    await pickAda(tester, text);
    await cursorAt(tester, text, 2);
    await type(tester, text, 'x');
    expect(text.text, '@Axda ');
    expect(text.mentions, isEmpty);
  });

  testWidgets('pasting before a mention moves it; pasting over it drops it', (tester) async {
    final text = await field(tester);
    await pickAda(tester, text);
    await cursorAt(tester, text, 0);
    clipboard = 'hello ';
    final editable = tester.state<EditableTextState>(find.byType(EditableText));
    await editable.pasteText(SelectionChangedCause.keyboard);
    await tester.pump();
    expect(text.text, 'hello @Ada ');
    expect(text.mentions, [const PickedMention(6, 10, ada)]);
    // A pasted "@Ada" is only text.
    await cursorAt(tester, text, text.text.length);
    clipboard = '@Ada';
    await editable.pasteText(SelectionChangedCause.keyboard);
    await tester.pump();
    expect(text.text, 'hello @Ada @Ada');
    expect(text.mentions, [const PickedMention(6, 10, ada)]);
    // Pasting over the whole of it.
    tester.testTextInput.updateEditingValue(text.value.copyWith(selection: const TextSelection(baseOffset: 6, extentOffset: 10)));
    await tester.pump();
    clipboard = 'Bo';
    await editable.pasteText(SelectionChangedCause.keyboard);
    await tester.pump();
    expect(text.text, 'hello Bo @Ada');
    expect(text.mentions, isEmpty);
  });

  testWidgets('clearing the box clears its mentions; an edit loads them back', (tester) async {
    final text = await field(tester);
    await pickAda(tester, text);
    text.clear();
    await tester.pump();
    expect(text.text, '');
    expect(text.mentions, isEmpty);
    final (body, picked) = decodeMentions('hey <@$ada>, and <@$sam1>', (aci) => aci == ada ? '@Ada' : 'Sam');
    text.setWithMentions(body, picked);
    await tester.pump();
    expect(text.text, 'hey @Ada, and @Sam');
    expect(text.mentions, [const PickedMention(4, 8, ada), const PickedMention(14, 18, sam1)]);
    // The mention is drawn as one.
    final span = text.buildTextSpan(context: tester.element(find.byType(TextField)), withComposing: false);
    expect(span.children!.whereType<TextSpan>().where((s) => s.style?.fontWeight == FontWeight.w600).map((s) => s.text), ['@Ada', '@Sam']);
  });

  testWidgets('a word being composed is underlined while the mention stays drawn', (tester) async {
    final text = await field(tester);
    await pickAda(tester, text);
    // Gboard composes the word being typed.
    tester.testTextInput.updateEditingValue(const TextEditingValue(
        text: '@Ada hello', selection: TextSelection.collapsed(offset: 10), composing: TextRange(start: 5, end: 10)));
    await tester.pump();
    expect(text.mentions, [const PickedMention(0, 4, ada)]);
    final span = text.buildTextSpan(context: tester.element(find.byType(TextField)), withComposing: true);
    final pieces = span.children!.whereType<TextSpan>().toList();
    expect(pieces.where((s) => s.style?.fontWeight == FontWeight.w600).map((s) => s.text), ['@Ada']);
    expect(pieces.where((s) => s.style?.decoration == TextDecoration.underline).map((s) => s.text), ['hello']);
  });
}
