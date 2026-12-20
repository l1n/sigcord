// Randomized checks of the pure-Dart helpers that turn view JSON into UI
// decisions. Fixed seed so failures reproduce.
import 'dart:math';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/emoji.dart';
import 'package:signal_guilds/home.dart';
import 'package:signal_guilds/theme.dart';

final _rng = Random(20261213);

String _randomString() {
  final len = _rng.nextInt(40);
  return String.fromCharCodes(List.generate(len, (_) => _rng.nextBool() ? 32 + _rng.nextInt(95) : 0x80 + _rng.nextInt(0xD000)));
}

dynamic _randomJson(int depth) {
  switch (_rng.nextInt(depth > 2 ? 5 : 7)) {
    case 0:
      return null;
    case 1:
      return _rng.nextBool();
    case 2:
      return _rng.nextInt(1 << 31) - (1 << 30);
    case 3:
      return _randomString();
    case 4:
      return _rng.nextDouble();
    case 5:
      return List.generate(_rng.nextInt(4), (_) => _randomJson(depth + 1));
    default:
      return {for (var i = 0; i < _rng.nextInt(4); i++) _randomString(): _randomJson(depth + 1)};
  }
}

void main() {
  test('avatarColor is total and stable for arbitrary strings', () {
    for (var i = 0; i < 2000; i++) {
      final s = _randomString();
      expect(avatarColor(s), avatarColor(s));
      expect(avatarColor(s).a, 1.0);
    }
  });

  test('roleColor maps any 24-bit colour to an opaque Color', () {
    for (var i = 0; i < 2000; i++) {
      final c = _rng.nextInt(0x1000000);
      expect(roleColor(c), Color(0xFF000000 | c));
    }
  });

  test('roleColor never throws on arbitrary JSON', () {
    for (var i = 0; i < 2000; i++) {
      final v = _randomJson(0);
      final c = roleColor(v);
      expect(c == null || c.a == 1.0, isTrue);
      if (v is! int) expect(c, isNull);
    }
  });

  test('channelIcon never throws on arbitrary channel JSON', () {
    final icons = [Icons.tag, Icons.lock_rounded, Icons.campaign_rounded, Icons.group_rounded];
    for (var i = 0; i < 2000; i++) {
      final ch = <String, dynamic>{
        for (final k in ['kind', 'locked', 'name', 'group'])
          if (_rng.nextBool()) k: _rng.nextInt(4) == 0 ? ['text', 'announcement', 'group'][_rng.nextInt(3)] : _randomJson(0),
      };
      expect(icons.contains(channelIcon(ch)), isTrue);
    }
    expect(channelIcon(null), Icons.tag);
  });

  test('pendingSegments never drops or duplicates non-emoji text', () {
    for (var i = 0; i < 2000; i++) {
      final s = _randomString();
      final segs = pendingSegments(s);
      final text = segs.where((x) => x['t'] == 'text').map((x) => x['text'] as String).join();
      final holes = segs.where((x) => x['t'] == 'pending').length;
      final kept = s.characters.where((g) => !maybeEmojiGrapheme(g)).join();
      expect(text, kept);
      expect(holes, s.characters.where(maybeEmojiGrapheme).length);
      // Adjacent text segments are merged.
      for (var j = 1; j < segs.length; j++) {
        expect(segs[j]['t'] == 'text' && segs[j - 1]['t'] == 'text', isFalse);
      }
    }
  });

  test('maybeHasEmoji catches every standard emoji form', () {
    for (final e in ['👍', '❤️', '👋🏽', '1️⃣', '🏳️‍🌈', '👁️‍🗨️', '©️', '☺️', '🇺🇦']) {
      expect(maybeHasEmoji(e), isTrue, reason: e);
    }
    for (final t in ['plain', 'café', '日本語', 'Ελληνικά', '']) {
      expect(maybeHasEmoji(t), isFalse, reason: t);
    }
  });

  test('Twemoji.pick prefers the first bundled name', () {
    expect(Twemoji.pick(null), isNull);
    expect(Twemoji.pick([]), isNull);
    expect(Twemoji.pick(['1f44d.png']), '1f44d.png');
  });
}
