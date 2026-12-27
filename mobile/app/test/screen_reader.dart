// What a screen reader says, for the tests: every place TalkBack or
// VoiceOver stops at, in the order they go, with its words, what kind of
// thing it is, its state and what can be done there. Read from Flutter's
// semantics tree, which is all either is given (docs/design/screen-readers.md).
import 'dart:ui' show CheckedState, Rect, SemanticsAction, Tristate;

import 'package:flutter/rendering.dart' show SemanticsData, SemanticsNode;
import 'package:flutter/semantics.dart' show CustomSemanticsAction;
import 'package:flutter_test/flutter_test.dart';

/// One stop.
class Heard {
  Heard(this.node) : data = node.getSemanticsData();
  final SemanticsNode node;
  final SemanticsData data;

  /// Its words, as Android's side joins them; the tooltip where that's all
  /// there is.
  String get words {
    final said = [data.value, data.label, data.hint].where((s) => s.trim().isNotEmpty).join(', ');
    return said.isNotEmpty ? said : data.tooltip;
  }

  /// "button", "text field", …; empty for plain text.
  String get kind {
    final f = data.flagsCollection;
    if (f.isTextField) return 'text field';
    if (f.isToggled != Tristate.none) return 'switch';
    if (f.isInMutuallyExclusiveGroup) return 'radio button';
    if (f.isChecked != CheckedState.none) return 'checkbox';
    if (f.isSlider) return 'slider';
    if (f.isButton) return 'button';
    if (f.isLink) return 'link';
    if (f.isHeader) return 'heading';
    if (f.isImage) return 'image';
    return '';
  }

  List<String> get states {
    final f = data.flagsCollection;
    return [
      if (f.isToggled == Tristate.isTrue || f.isChecked == CheckedState.isTrue) 'on',
      if (f.isToggled == Tristate.isFalse || f.isChecked == CheckedState.isFalse) 'off',
      if (f.isSelected == Tristate.isTrue) 'selected',
      if (f.isExpanded == Tristate.isTrue) 'open',
      if (f.isExpanded == Tristate.isFalse) 'closed',
      if (f.isEnabled == Tristate.isFalse) 'disabled',
      if (f.isLiveRegion) 'live',
    ];
  }

  bool can(SemanticsAction a) => data.hasAction(a);

  /// What pressing does something to: it has to have a name.
  bool get pressed => can(SemanticsAction.tap) || can(SemanticsAction.longPress) || can(SemanticsAction.increase);

  /// The named actions of its menu.
  List<String> get actions => [
        // (One without a label is what a tap's hint says it does.)
        for (final id in data.customSemanticsActionIds ?? const <int>[])
          if (CustomSemanticsAction.getAction(id)?.label case final String name) name,
      ];

  Rect get place {
    var r = node.rect;
    for (SemanticsNode? n = node; n != null; n = n.parent) {
      final t = n.transform;
      if (t != null) r = MatrixUtilsRect.through(t.storage, r);
    }
    return r;
  }

  @override
  String toString() => [
        words.replaceAll('\n', ' / '),
        if (kind.isNotEmpty) kind,
        ...states,
        if (can(SemanticsAction.longPress)) 'long press',
        if (actions.isNotEmpty) 'actions: ${actions.join(', ')}',
      ].join(' | ');
}

/// A rect through a 4x4 transform (translations and scales, as a tree has).
abstract final class MatrixUtilsRect {
  static Rect through(List<double> m, Rect r) {
    double x(double a, double b) => m[0] * a + m[4] * b + m[12];
    double y(double a, double b) => m[1] * a + m[5] * b + m[13];
    return Rect.fromLTRB(x(r.left, r.top), y(r.left, r.top), x(r.right, r.bottom), y(r.right, r.bottom));
  }
}

/// Every stop on the screen, in order. The test must have semantics on
/// ([WidgetTester.ensureSemantics]).
List<Heard> heard(WidgetTester tester) => [for (final n in tester.semantics.simulatedAccessibilityTraversal()) Heard(n)];

/// The same, as lines to compare or print.
List<String> heardLines(WidgetTester tester) => [for (final h in heard(tester)) '$h'];

/// What can be pressed and says nothing: where, and what's round it.
List<String> unnamed(WidgetTester tester) {
  final all = heard(tester);
  return [
    for (final (i, h) in all.indexed)
      if (h.pressed && h.words.trim().isEmpty)
        '${h.place} ${h.kind.isEmpty ? 'a tap' : h.kind}, after "${i == 0 ? '' : all[i - 1].words}"',
  ];
}

/// What's wrong with the screen for whoever can't see it, each with where:
/// nothing to say, nothing to press, not said to be pressable, or read
/// twice. Not whether the words are the right ones.
///
/// [holdsForIds]: its rows are held for Developer Mode's ids and nothing
/// else (copy_ids.dart), which a screen reader isn't told of.
List<String> wrong(WidgetTester tester, {bool holdsForIds = false}) {
  final all = heard(tester);
  final out = [for (final u in unnamed(tester)) 'has no name: $u'];
  for (final (i, h) in all.indexed) {
    final after = i == 0 ? 'first' : 'after "${all[i - 1].words}"';
    if (h.words.trim().isEmpty && !h.pressed) out.add('stops and says nothing: ${h.place}, $after');
    // Its row draws the tap, and its Semantics leaves the row's out.
    if (const {'button', 'switch', 'checkbox', 'radio button'}.contains(h.kind) && !h.pressed && !h.states.contains('disabled')) {
      out.add('can\'t be pressed: $h');
    }
    // Flutter's iPhone side makes a switch of it, and one that isn't said to
    // work is "dimmed" (FlutterSwitchSemanticsObject).
    final f = h.data.flagsCollection;
    if ((f.isToggled != Tristate.none || f.isChecked != CheckedState.none) && !f.isInMutuallyExclusiveGroup && f.isEnabled == Tristate.none) {
      out.add('reads as dimmed on an iPhone: $h');
    }
    // VoiceOver only says what's a button. A message isn't one (its hint
    // says what a tap does), a tab says so, and Material's own barrier
    // behind a sheet isn't ours to name.
    if (h.can(SemanticsAction.tap) && h.kind.isEmpty && h.actions.isEmpty && !h.words.contains(RegExp(r'\nTab \d+ of \d+|^Scrim$|^Dismiss$'))) {
      out.add('isn\'t said to be a button: $h');
    }
    if (!holdsForIds && h.can(SemanticsAction.longPress) && h.actions.isEmpty && h.kind != 'text field') out.add('only does it when held, which VoiceOver can\'t: $h');
    // A finger moved over the screen finds what's on top: a part as big as
    // what it's in (a file as its whole message) hides it.
    final around = [for (var n = h.node.parent; n != null; n = n.parent) n];
    for (final o in all) {
      if (h.pressed && o.pressed && around.contains(o.node) && _covers(h.place, o.place)) out.add('covers what it\'s in: $h over "${o.words}"');
    }
    final parts = h.words.split('\n').map((p) => p.trim()).where((p) => p.length > 2).toList();
    for (final (n, p) in h.kind == 'text field' ? const <(int, String)>[] : parts.indexed) {
      if (parts.indexed.any((o) => o.$1 != n && (o.$2.startsWith('$p, ') || o.$2 == p && o.$1 < n))) out.add('says "$p" twice: $h');
    }
  }
  return out;
}

/// Leaves next to nothing of [under] to touch.
bool _covers(Rect over, Rect under) {
  final both = over.intersect(under);
  if (both.isEmpty || under.isEmpty) return false;
  return both.width * both.height > .9 * under.width * under.height;
}

/// The one stop whose words start with [start].
Heard hear(WidgetTester tester, Pattern start) {
  final all = heard(tester);
  final hits = [for (final h in all) if (h.words.startsWith(start)) h];
  if (hits.length != 1) fail('${hits.length} stops start with "$start":\n${all.join('\n')}');
  return hits.single;
}

/// Double-tapped with a screen reader on: the stop's own tap, not a touch.
Future<void> press(WidgetTester tester, Pattern start, {SemanticsAction action = SemanticsAction.tap}) async {
  final h = hear(tester, start);
  if (!h.can(action)) fail('"$h" can\'t be $action');
  h.node.owner!.performAction(h.node.id, action);
  await tester.pump();
}

/// Picked from a stop's menu of actions.
Future<void> act(WidgetTester tester, Pattern start, String name) async {
  final h = hear(tester, start);
  final id = (h.data.customSemanticsActionIds ?? const <int>[]).where((i) => CustomSemanticsAction.getAction(i)?.label == name).firstOrNull;
  if (id == null) fail('"$h" has no "$name"');
  h.node.owner!.performAction(h.node.id, SemanticsAction.customAction, id);
  await tester.pump();
}

/// The call in Dart source [s] that starts at [at], to its closing bracket:
/// for the test that reads the source.
String callAt(String s, int at) {
  var depth = 0;
  String? quote;
  for (var i = s.indexOf('(', at); i < s.length; i++) {
    final c = s[i];
    if (quote != null) {
      if (c == r'\') {
        i++;
      } else if (c == quote) {
        quote = null;
      }
    } else if (c == '/' && s.startsWith('//', i)) {
      i = s.indexOf('\n', i);
    } else if (c == "'" || c == '"') {
      quote = c;
    } else if ('([{'.contains(c)) {
      depth++;
    } else if (')]}'.contains(c) && --depth == 0) {
      return s.substring(at, i + 1);
    }
  }
  return s.substring(at);
}
