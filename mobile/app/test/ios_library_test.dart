// The iPhone's app is linked with the Rust library inside it, and a release
// build drops every function nothing calls. Dart looks its functions up by
// name, which the linker can't see, so they're named in Rust.xcconfig. One
// that wasn't (sg_tls_selftest) kept every iPhone from starting at all, and
// no simulator showed it: a debug build drops nothing.
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

Set<String> _all(RegExp r, String text) => {for (final m in r.allMatches(text)) m[1]!};

String _sources(String dir, String end) =>
    [for (final f in Directory(dir).listSync(recursive: true).whereType<File>()) if (f.path.endsWith(end)) f.readAsStringSync()].join('\n');

void main() {
  final looked = _all(RegExp(r"""['"](sg_[a-z0-9_]+)['"]"""), _sources('lib', '.dart'));
  final kept = _all(RegExp(r'-Wl,-u,_(sg_[a-z0-9_]+)'), File('ios/Flutter/Rust.xcconfig').readAsStringSync());
  final made = _all(RegExp(r'extern "C" fn (sg_[a-z0-9_]+)'), _sources('../rust/guild-ffi/src', '.rs'));

  test('every function Dart looks up is kept in the iPhone’s app', () {
    expect(looked, containsAll(['sg_start', 'sg_call', 'sg_pure', 'sg_map_tile']), reason: 'the search itself works');
    expect(looked.difference(kept), isEmpty, reason: 'name them in ios/Flutter/Rust.xcconfig');
  });

  test('opened one way: by what a Mac finds and Linux doesn’t, its tests fail on GitHub', () {
    final opens = [for (final f in Directory('lib').listSync().whereType<File>()) if (f.readAsStringSync().contains('DynamicLibrary.')) f.uri.pathSegments.last];
    expect(opens, ['core_library.dart']);
  });

  test('and the library has them all', () {
    expect(looked.union(kept).difference(made), isEmpty);
  });
}
