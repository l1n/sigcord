// What Dart asks the phone's own side, and which phones answer. "Show on my
// computer" called shareToSignal, which only Android had: on an iPhone the
// button went grey and that was all. So every call is answered on both, or
// it's in the lists below with what the other phone does without it. Read
// from the sources, as a missing answer is only heard on a real phone.
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

/// Not on an iPhone, by channel, or "channel method".
const _androidOnly = <String, String>{
  'background': 'staying connected in the background, and rings over the lock screen: iOS has neither for us. NativeBackground takes no answer for one',
  'update': 'installing our own APK: iOS installs through its page. UpdateNative takes no answer for one',
  'move': 'moving in from the old Android package. To MoveNative no answer is no old app',
  'listening': 'the song other apps play is read from their notifications (map_listening.dart)',
  'reader': 'Flutter doesn’t tell TalkBack’s pauses; asked on Android alone (screen_reader.dart)',
  'files launchLink': 'signal.group links open the app on Android alone; no answer is none',
  'files sdkInt': 'Android’s own version, asked there alone (copied.dart)',
  'files saveCopy': 'the share sheet has Save to Files (backups.dart offers it on Android only)',
};

/// Not on Android.
const _iphoneOnly = <String, String>{
  'linking hold': 'a background task while a code is out; Android has background linking, its foreground service (LinkNative.hold picks)',
};

/// Without lines that are comments.
String _read(File f) => f.readAsStringSync().replaceAll(RegExp(r'^\s*//.*$', multiLine: true), '');
List<File> _files(String dir, String end) => [
      for (final f in Directory(dir).listSync(recursive: true).whereType<File>())
        if (f.path.endsWith(end)) f
    ];
Set<String> _all(RegExp r, String s) => {for (final m in r.allMatches(s)) m[1]!};
Set<String> _quoted(Iterable<String> parts) => {for (final p in parts) ..._all(RegExp(r'"(\w+)"'), p)};

const _type = r'(?:<(?:[^<>(]|<[^<>]*>)*>)?';

/// "channel method" for each call in lib/, straight or by a helper that
/// takes the method's name first (`_call('state')`).
Set<String> _calls() {
  final out = <String>{};
  for (final f in _files('lib', '.dart')) {
    final s = _read(f);
    final channels = _all(RegExp(r"MethodChannel\('signal_guilds/([\w/]+)'\)"), s);
    if (channels.isEmpty) continue;
    final helpers = {
      for (final m in RegExp(r'(\w+)' '$_type' r'\(\s*String (\w+)[^{;]*?\)\s*(?:async\s*)?(?:=>|\{)').allMatches(s))
        if (RegExp(r'invoke(?:Map|List)?Method' '$_type' r'\(\s*' '${m[2]}' r'\b').hasMatch(s.substring(m.end, (m.end + 400).clamp(0, s.length)))) m[1]!
    };
    final names = _all(RegExp(r'invoke(?:Map|List)?Method' '$_type' r"\(\s*'(\w+)'"), s);
    for (final h in helpers) {
      names.addAll(_all(RegExp(r'(?<![\w.])' '$h$_type' r"\(\s*'(\w+)'"), s));
    }
    expect(channels.length, 1, reason: '${f.path} has several channels: say which its calls are for (give one a file of its own)');
    out.addAll([for (final n in names) '${channels.single} $n']);
  }
  return out;
}

/// What each Swift class with a channel handles.
Set<String> _iphone() {
  final types = <String, String>{};
  final start = RegExp(r'^(?:@\w+ )*(?:\w+ )*(?:class|extension|struct|enum) (\w+)', multiLine: true);
  for (final f in _files('ios/Runner', '.swift')) {
    final s = _read(f);
    final at = start.allMatches(s).toList();
    for (var i = 0; i < at.length; i++) {
      types.update(at[i][1]!, (v) => v + s.substring(at[i].start, i + 1 < at.length ? at[i + 1].start : s.length),
          ifAbsent: () => s.substring(at[i].start, i + 1 < at.length ? at[i + 1].start : s.length));
    }
  }
  return {
    for (final s in types.values)
      for (final c in _all(RegExp(r'name: "signal_guilds/([\w/]+)"'), s))
        for (final m in {
          ..._quoted(_all(RegExp(r'case ((?:"\w+"(?:,\s*)?)+)[^:]*:'), s)),
          ..._all(RegExp(r'method == "(\w+)"'), s),
        })
          '$c $m'
  };
}

/// What the Kotlin files with a channel handle: where it's named, or where
/// the class it's handed to is.
Set<String> _android() {
  final files = [for (final f in _files('android/app/src', '.kt')) _read(f)];
  Set<String> handled(String s) => {..._quoted(_all(RegExp(r'((?:"\w+"(?:,\s*)?)+)\s*->'), s)), ..._all(RegExp(r'method == "(\w+)"'), s)};
  return {
    for (final s in files)
      for (final m in RegExp(r'(?:(\w+)(?:\.\w+)?\((?:\w+, )?)?MethodChannel\(\w+, "signal_guilds/([\w/]+)"').allMatches(s))
        for (final n in {
          ...handled(s),
          for (final o in files)
            if (m[1] != null && RegExp('(?:class|object) ${m[1]}\\b').hasMatch(o)) ...handled(o),
        })
          '${m[2]} $n'
  };
}

void main() {
  late final calls = _calls();
  void answered(String where, Set<String> by, Map<String, String> known) {
    expect(calls.length, greaterThan(90), reason: 'the search itself works');
    final lost = {for (final c in calls.difference(by)) if (!known.containsKey(c) && !known.containsKey(c.split(' ').first)) c};
    expect(lost, isEmpty, reason: '$where doesn’t answer these. Write it there, or say above what happens without');
    final silent = calls.difference(by);
    expect([for (final k in known.keys) if (!silent.any((c) => c == k || c.startsWith('$k '))) k], isEmpty, reason: 'answered on $where by now: take it off the list');
  }

  test('an iPhone answers every call', () => answered('an iPhone', _iphone(), _androidOnly));
  test('Android answers every call', () => answered('Android', _android(), _iphoneOnly));
}
