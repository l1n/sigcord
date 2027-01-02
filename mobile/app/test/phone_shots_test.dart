// The pictures `./dev shot --phone` draws (shots/walk.dart): the same each
// time, so two can be compared, and a step that can't be done says what was
// there instead.

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

import '../shots/walk.dart';

void main() {
  late Directory out;
  setUp(() => out = Directory.systemTemp.createTempSync('sg-phone-shots'));
  tearDown(() => out.deleteSync(recursive: true));
  Map<String, dynamic> asked([String lang = 'en']) =>
      {'lang': lang, 'text': 1, 'theme': 'nested', 'ios': false, 'dpr': 1, 'width': 360, 'height': 640, 'out': out.path};
  const menu = [
    ['hold', "who's up for the 2am build"],
    ['wait', 'Create Thread'],
  ];

  testWidgets('a walk', (tester) async {
    for (final name in ['one', 'two']) {
      await Walk(tester, asked(), {'name': name, 'steps': menu}).go();
    }
    final one = File('${out.path}/one.png').readAsBytesSync(), two = File('${out.path}/two.png').readAsBytesSync();
    expect(one.length, greaterThan(20000), reason: 'there is something on it');
    expect(two, one, reason: 'the same walk, the same picture');
  });

  test('the made-up language, capitals too, is plain English', () {
    expect(plain('[Ƒŕîîééñð Ṁååþ]'), 'friend map');
    expect(plain('[Ɓûûžž]'), 'buzz');
  });

  testWidgets('by the English words in another language', (tester) async {
    await Walk(tester, asked('en-XA'), {
      'name': 'made-up',
      'steps': [
        ...menu,
        ['back', ''],
        ['gone', 'Create Thread'],
      ],
    }).go();
  });

  testWidgets('a step that can\'t be done', (tester) async {
    await expectLater(
      Walk(tester, asked(), {
        'name': 'lost',
        'steps': [
          ['tap', 'No such button'],
        ],
      }).go(),
      throwsA(isA<TestFailure>().having((f) => f.message, 'what it says', allOf(contains('step 1, tap No such button'), contains('Message #general')))),
    );
    expect(File('${out.path}/lost-failed.png').existsSync(), isTrue);
  });
}
