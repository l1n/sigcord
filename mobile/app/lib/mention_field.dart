// The composer's @mentions. Each one picked from the list is a range of
// the text and the ACI it names, kept right as the text around it is
// edited, never looked up again by name: then "@Adam" typed by hand after
// picking "@Ada", or two people who share a name, can't reach the wrong
// person. guild-core writes them out as <@aci> (`mention_encode`) and
// says whom to offer (`mention_candidates`), the same as for the desktop
// (guild_core::mention; see DESIGN.md, What we type).
import 'dart:math' as math;

import 'package:flutter/widgets.dart';

import 'theme.dart' show Palette;

/// A picked mention: [start] to [end] of the composer's text (UTF-16 code
/// units, as Dart counts), naming [aci].
@immutable
class PickedMention {
  const PickedMention(this.start, this.end, this.aci);
  final int start;
  final int end;
  final String aci;

  /// As `mention_encode` takes it.
  Map<String, dynamic> toJson() => {'start': start, 'len': end - start, 'aci': aci};

  @override
  bool operator ==(Object other) => other is PickedMention && other.start == start && other.end == end && other.aci == aci;
  @override
  int get hashCode => Object.hash(start, end, aci);
  @override
  // Not translated: for us.
  String toString() => 'PickedMention($start, $end, $aci)';
}

/// The composer's controller: its text and the mentions picked in it.
///
/// As the text changes, a mention before the change moves with it and one
/// after it stays. Deleting into a mention takes all of it, as a pill goes
/// whole on the desktop; typing inside one leaves its text, no longer a
/// mention.
class MentionController extends TextEditingController {
  MentionController({super.text});

  List<PickedMention> _picked = const [];

  /// In the order they come in the text.
  List<PickedMention> get mentions => _picked;

  @override
  set value(TextEditingValue next) {
    final prev = super.value;
    if (_picked.isEmpty || prev.text == next.text) {
      super.value = next;
      return;
    }
    final (p, oldEnd, newEnd) = _edit(prev.text, next.text, next.selection);
    final kept = <PickedMention>[];
    var lo = p, hi = oldEnd;
    final deletion = newEnd == p;
    for (final m in _picked) {
      if (m.end <= p) {
        kept.add(m);
      } else if (m.start >= oldEnd) {
        kept.add(PickedMention(m.start + newEnd - oldEnd, m.end + newEnd - oldEnd, m.aci));
      } else if (deletion) {
        // Reached into: it goes whole.
        lo = math.min(lo, m.start);
        hi = math.max(hi, m.end);
      }
      // Typed into: its text stays, as text.
    }
    if (deletion && (lo < p || hi > oldEnd)) {
      final t = prev.text.replaceRange(lo, hi, '');
      _picked = [
        for (final m in _picked)
          if (m.end <= lo) m else if (m.start >= hi) PickedMention(m.start - (hi - lo), m.end - (hi - lo), m.aci),
      ];
      super.value = TextEditingValue(text: t, selection: TextSelection.collapsed(offset: lo));
      return;
    }
    _picked = kept;
    super.value = next;
  }

  /// Put "@[name] " in place of [start] to [end] (the "@que" typed so far)
  /// as a mention of [aci], with the cursor after it.
  void insertMention(int start, int end, String name, String aci) {
    final label = '@$name';
    final t = text.replaceRange(start, end, '$label ');
    final shift = label.length + 1 - (end - start);
    _picked = [
      for (final m in _picked)
        if (m.end <= start) m else if (m.start >= end) PickedMention(m.start + shift, m.end + shift, m.aci),
      PickedMention(start, start + label.length, aci),
    ]..sort((a, b) => a.start.compareTo(b.start));
    super.value = TextEditingValue(text: t, selection: TextSelection.collapsed(offset: start + label.length + 1));
  }

  /// Fill the box with [text] and the mentions picked in it (a message
  /// being edited), the cursor at the end.
  void setWithMentions(String text, List<PickedMention> picked) {
    _picked = [
      for (final m in picked)
        if (m.start >= 0 && m.start < m.end && m.end <= text.length) m,
    ]..sort((a, b) => a.start.compareTo(b.start));
    super.value = TextEditingValue(text: text, selection: TextSelection.collapsed(offset: text.length));
  }

  /// Keep the text, as text: the mentions in it are no longer picked.
  void forgetMentions() => _picked = const [];

  @override
  TextSpan buildTextSpan({required BuildContext context, TextStyle? style, required bool withComposing}) {
    final t = text;
    final picked = [for (final m in _picked) if (m.end <= t.length) m];
    if (picked.isEmpty) return super.buildTextSpan(context: context, style: style, withComposing: withComposing);
    // Pieces between mention and composing-word edges: a mention drawn as
    // one, and the word a keyboard is composing underlined, as usual.
    final composing = withComposing && value.isComposingRangeValid ? value.composing : TextRange.empty;
    final cuts = <int>{0, t.length, for (final m in picked) ...[m.start, m.end], if (composing.isValid) ...[composing.start, composing.end]}.toList()..sort();
    final mention = TextStyle(color: Palette.mentionText, fontWeight: FontWeight.w600, backgroundColor: Palette.accent.withAlpha(0x4D));
    const underline = TextStyle(decoration: TextDecoration.underline);
    final children = <TextSpan>[];
    for (var i = 0; i + 1 < cuts.length; i++) {
      final (a, b) = (cuts[i], cuts[i + 1]);
      if (a == b) continue;
      var st = picked.any((m) => m.start <= a && b <= m.end) ? mention : null;
      if (composing.isValid && composing.start <= a && b <= composing.end) st = (st ?? const TextStyle()).merge(underline);
      children.add(TextSpan(text: t.substring(a, b), style: st));
    }
    return TextSpan(style: style, children: children);
  }
}

/// The one edit that made [a] into [b]: a[p, oldEnd) became b[p, newEnd).
/// Where the cursor ended up says which of equal characters were touched
/// (backspacing the "a" of "@Ada" in "@Adaa" is a change inside the
/// mention, not after it); without one, the shortest change.
(int, int, int) _edit(String a, String b, TextSelection sel) {
  final c = sel.isValid && sel.isCollapsed ? sel.baseOffset : -1;
  if (c >= 0 && c <= b.length) {
    final oldEnd = a.length - (b.length - c);
    if (oldEnd >= 0 && a.substring(oldEnd) == b.substring(c)) {
      final lim = math.min(oldEnd, c);
      var p = 0;
      while (p < lim && a.codeUnitAt(p) == b.codeUnitAt(p)) {
        p++;
      }
      return (p, oldEnd, c);
    }
  }
  final lim = math.min(a.length, b.length);
  var p = 0;
  while (p < lim && a.codeUnitAt(p) == b.codeUnitAt(p)) {
    p++;
  }
  var s = 0;
  while (s < lim - p && a.codeUnitAt(a.length - 1 - s) == b.codeUnitAt(b.length - 1 - s)) {
    s++;
  }
  return (p, a.length - s, b.length - s);
}

/// A message's source (its mentions as <@aci>) for the box: each mention
/// as "@Name", picked. [nameOf] names an ACI.
(String, List<PickedMention>) decodeMentions(String source, String Function(String aci) nameOf) {
  final out = StringBuffer();
  final picked = <PickedMention>[];
  var at = 0;
  for (final m in RegExp(r'<@([^>\s]+)>').allMatches(source)) {
    out.write(source.substring(at, m.start));
    final aci = m.group(1)!;
    var name = nameOf(aci);
    if (!name.startsWith('@')) name = '@$name';
    final start = out.length;
    out.write(name);
    picked.add(PickedMention(start, out.length, aci));
    at = m.end;
  }
  out.write(source.substring(at));
  return (out.toString(), picked);
}
