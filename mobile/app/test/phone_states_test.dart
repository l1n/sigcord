// Every step of the phone's pictures (shots/states.txt) can still be done: a
// button that gets another name takes its picture with it, and nobody saw
// until one was asked for.

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

import '../shots/walk.dart';

void main() {
  late Directory out;
  setUp(() => out = Directory.systemTemp.createTempSync('sg-phone-states'));
  tearDown(() => out.deleteSync(recursive: true));

  // As scripts/phone_shots.py reads them.
  final states = <String, List<List<String>>>{};
  for (final line in File('shots/states.txt').readAsLinesSync()) {
    final said = line.replaceFirst(RegExp(r'(^|\s)#.*'), '').trim();
    if (said.isEmpty) continue;
    if (said.startsWith('[')) {
      states[said.substring(1, said.length - 1)] = [];
    } else {
      final at = said.indexOf(' ');
      states.values.last.add(at < 0 ? [said, ''] : [said.substring(0, at), said.substring(at + 1).trim()]);
    }
  }
  test('there are states', () => expect(states.length, greaterThan(20)));
  for (final MapEntry(key: name, value: steps) in states.entries) {
    testWidgets(name, (tester) => Walk(tester, {'lang': 'en', 'text': 1, 'theme': 'nested', 'ios': false, 'dpr': 1, 'width': 412, 'height': 915, 'out': out.path}, {'name': name, 'steps': steps}).go());
  }
}
