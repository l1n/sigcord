// Golden vectors (crates/guild-core/tests/vectors; see
// docs/design/shared-logic.md): the phone's copies of core's logic against
// core's answers, a case the phone gets wrong today skipped with the batch
// that fixes it; and core itself through sg_pure (lib/pure.dart), from a
// host build of the library.

import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/mute_state.dart';
import 'package:signal_guilds/pure.dart';
import 'package:signal_guilds/theme.dart' show avatarColor, avatarColors, initialOf;

typedef Json = Map<String, dynamic>;

/// `flutter test` runs in mobile/app.
final vectors = Directory('../../crates/guild-core/tests/vectors');

/// A vector file's Dart copies: each takes a case's `in` and gives what
/// should equal its `out`.
final Map<String, Map<String, Object? Function(Json)>> copies = {
  'mute_state': {
    'MuteState': (i) {
      final s = MuteState(muted: i['muted'] as bool);
      return [
        for (final op in (i['ops'] as List).cast<String>())
          () {
            final before = s.copy();
            switch (op) {
              case 'toggle_mute':
                s.toggleMute();
              case 'toggle_deafen':
                s.toggleDeafen();
              case 'mute':
                s.setMuted(true);
              case 'unmute':
                s.setMuted(false);
              case 'deafen':
                s.setDeafened(true);
              case 'undeafen':
                s.setDeafened(false);
              default:
                throw ArgumentError('no such op $op');
            }
            final (mic, ears) = before.changes(s);
            return {'mic_off': s.micOff, 'muted': s.muted, 'deafened': s.deafened, 'changes': [mic, ears]};
          }(),
      ];
    },
  },
};

void main() {
  final files = {
    for (final f in vectors.listSync().whereType<File>().where((f) => f.path.endsWith('.json')))
      f.uri.pathSegments.last.replaceAll('.json', ''): jsonDecode(f.readAsStringSync()) as Json,
  };

  test('every vector file with a Dart copy has its check here, and only those', () {
    expect(files, isNotEmpty);
    final withDart = {for (final e in files.entries) if (e.value['dart'] != null) e.key};
    expect(copies.keys.toSet(), withDart);
  });

  for (final MapEntry(key: name, value: file) in files.entries) {
    final cases = (file['cases'] as List).cast<Json>();
    group(name, () {
      for (final MapEntry(key: copy, value: f) in (copies[name] ?? const {}).entries) {
        for (final c in cases) {
          final skip = (c['skip'] as Json?)?['dart'] as String?;
          test('$copy ${jsonEncode(c['in'])}', () {
            expect(f(c['in'] as Json), c['out']);
          }, skip: skip);
        }
      }
      // Core itself, through the pure door.
      final method = file['pure'] as String?;
      if (method != null) {
        for (final c in cases) {
          final skip = (c['skip'] as Json?)?['core'] as String? ?? _noHostLibrary;
          test('sg_pure $method ${jsonEncode(c['in'])}', () {
            expect(Pure.call(method, c['in'] as Json), c['out']);
          }, skip: skip);
        }
      }
    });
  }

  test('sg_pure refuses what isn’t a pure method, in words', () {
    expect(() => Pure.call('servers'), throwsA(isA<PureError>().having((e) => e.message, 'message', contains('no such pure method'))));
    expect(() => Pure.call('size_text', {'bytes': 'lots'}), throwsA(isA<PureError>()));
    expect(Pure.sizeText(15000), '15 KB');
    expect(Pure.memberOf([]), isNull);
    expect(Pure.storyBackgrounds(), hasLength(8));
  }, skip: _noHostLibrary);

  // What the avatars draw: core's pick (avatar_index) of the theme's
  // colours, and core's letters (initials).
  test('avatars draw core’s colour and letters', () {
    for (final c in (files['avatar_index']!['cases'] as List).cast<Json>()) {
      expect(avatarColor(c['in']['seed'] as String), avatarColors[c['out'] as int], reason: '${c['in']}');
    }
    for (final c in (files['initials']!['cases'] as List).cast<Json>()) {
      expect(initialOf(c['in']['name'] as String), c['out'], reason: '${c['in']}');
    }
  }, skip: _noHostLibrary);
}

/// Why sg_pure's tests can't run: no host library. Under ./dev test-all
/// (SG_FFI_HOST_LIB set) they always run.
final String? _noHostLibrary = Platform.environment['SG_FFI_HOST_LIB'] != null || File(Pure.hostLibrary).existsSync()
    ? null
    : 'no host build of guild-ffi at ${Pure.hostLibrary}: cargo build -p guild-ffi in mobile/rust, or ./dev test-all';
