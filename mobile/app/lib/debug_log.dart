// Settings → Debug log (docs/design/debug-log.md). The Rust core keeps the
// log (crates/guild-log: scrubbed of messages, names and numbers, two files
// of 5 MB); this shows its size and last lines, and shares, copies and
// clears it, and sends it to the developer when assets/update.json names
// one. Dart's own uncaught errors go into it too. Shaking the phone opens
// it as well (shake.dart).

import 'dart:convert';
import 'dart:ffi';
import 'dart:io';
import 'dart:isolate';

import 'package:ffi/ffi.dart';
import 'package:flutter/foundation.dart';
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'attachments.dart' show NativeFiles;
import 'copied.dart';
import 'pure.dart';
import 'store.dart' show GuildStore, Json;
import 'theme.dart';

// The screen's words are core's (guild_core::debug_log_words, with
// guild-log's note), the desktop's too.

/// Said before the log leaves the phone.
String get logNote => Pure.debugLogWords['note'] as String;

/// And what else its page says.
Map<String, dynamic> get _page => (Pure.debugLogWords['page'] as Map).cast<String, dynamic>();

/// The backend before linking, as the log's header says it.
String get notLinked => Pure.debugLogWords['not_linked'] as String;

/// Copy takes the newest this much: enough for a paste, not a whole log.
int get copyBytes => Pure.debugLogWords['copy_bytes'] as int;

/// What the screen needs of the log: the native library in the app, a fake
/// in tests (the library isn't loaded under `flutter test`).
abstract class LogSource {
  /// {"on": bool, "dir": String?, "bytes": int, "tail": String}
  Future<Json> info(int lines);

  /// The shareable .txt (header, then the log), written into [dir]; its path.
  Future<String> export(String dir, String backend);

  /// The header and the newest [maxBytes] of the log.
  Future<String> report(String backend, int maxBytes);

  Future<void> clear();
}

typedef _InfoC = Pointer<Utf8> Function(Uint32);
typedef _InfoD = Pointer<Utf8> Function(int);
typedef _ReqC = Pointer<Utf8> Function(Pointer<Utf8>);
typedef _VoidC = Void Function();
typedef _VoidD = void Function();
typedef _LogC = Void Function(Int32, Pointer<Utf8>, Pointer<Utf8>);
typedef _LogD = void Function(int, Pointer<Utf8>, Pointer<Utf8>);
typedef _FreeC = Void Function(Pointer<Utf8>);
typedef _FreeD = void Function(Pointer<Utf8>);

/// libguild_ffi's sg_log_* (guild-ffi/src/debug_log.rs).
class _Lib {
  _Lib() {
    final lib = Platform.isAndroid ? DynamicLibrary.open('libguild_ffi.so') : DynamicLibrary.process();
    info = lib.lookupFunction<_InfoC, _InfoD>('sg_log_info');
    export = lib.lookupFunction<_ReqC, _ReqC>('sg_log_export');
    report = lib.lookupFunction<_ReqC, _ReqC>('sg_log_report');
    clear = lib.lookupFunction<_VoidC, _VoidD>('sg_log_clear');
    log = lib.lookupFunction<_LogC, _LogD>('sg_log');
    free = lib.lookupFunction<_FreeC, _FreeD>('sg_free');
  }
  late final _InfoD info;
  late final Pointer<Utf8> Function(Pointer<Utf8>) export;
  late final Pointer<Utf8> Function(Pointer<Utf8>) report;
  late final _VoidD clear;
  late final _LogD log;
  late final _FreeD free;

  String take(Pointer<Utf8> p) {
    final s = p.toDartString();
    free(p);
    return s;
  }

  String ask(Pointer<Utf8> Function(Pointer<Utf8>) f, String req) {
    final p = req.toNativeUtf8();
    try {
      return take(f(p));
    } finally {
      malloc.free(p);
    }
  }
}

class NativeLog implements LogSource {
  const NativeLog();

  static _Lib? _loaded;
  static _Lib get _lib => _loaded ??= _Lib();

  @override
  Future<Json> info(int lines) async => jsonDecode(_lib.take(_lib.info(lines))) as Json;

  // Copying up to 10 MB: off the UI's isolate.
  // Not translated: the isolate's name.
  @override
  Future<String> export(String dir, String backend) async {
    final req = jsonEncode({'dir': dir, 'backend': backend});
    final r = jsonDecode(await Isolate.run(() {
      final l = _Lib();
      return l.ask(l.export, req);
    }, debugName: 'debug log export')) as Json;
    final path = r['path'] as String?;
    // Core's reason: the system's own words, mostly.
    if (path == null) throw '${r['err']}';
    return path;
  }

  @override
  // Not translated: the isolate's name.
  Future<String> report(String backend, int maxBytes) {
    final req = jsonEncode({'backend': backend, 'max_bytes': maxBytes});
    return Isolate.run(() {
      final l = _Lib();
      return l.ask(l.report, req);
    }, debugName: 'debug log copy');
  }

  @override
  Future<void> clear() async => _lib.clear();

  /// Tests hear the lines here.
  @visibleForTesting
  static void Function(String tag, String msg)? heard;

  /// A line from Dart; nothing if the library isn't there (tests).
  static void log(int level, String tag, String msg) {
    heard?.call(tag, msg);
    try {
      final t = tag.toNativeUtf8(), m = msg.toNativeUtf8();
      try {
        _lib.log(level, t, m);
      } finally {
        malloc.free(t);
        malloc.free(m);
      }
    } catch (_) {}
  }
}

/// Dart's uncaught errors into the log: what was thrown and where, the
/// first line of its text only (more could quote what someone typed).
void installDebugLog() {
  final before = FlutterError.onError;
  FlutterError.onError = (d) {
    NativeLog.log(1, 'dart', describeError(d.exception, d.stack));
    before?.call(d);
  };
  final beforeAsync = PlatformDispatcher.instance.onError;
  PlatformDispatcher.instance.onError = (e, st) {
    NativeLog.log(1, 'dart', describeError(e, st));
    return beforeAsync?.call(e, st) ?? false;
  };
}

/// "RangeError: Invalid value: …" and the top frames.
String describeError(Object e, StackTrace? st, {int frames = 6}) {
  var first = e.toString().split('\n').first;
  if (first.length > 200) first = '${first.substring(0, 200)}…';
  final top = (st?.toString() ?? '').split('\n').where((l) => l.trim().isNotEmpty).take(frames);
  return [first, ...top].join('\n');
}

/// Who Send to developer sends to: update.json's "developer", an ACI, as
/// core reads it (guild_core::updates::developer). Empty, missing or not an
/// ACI: no such button.
String parseDeveloper(String text) => Pure.updateConfig(text)['developer'] as String? ?? '';

Future<String> loadDeveloper() async {
  try {
    return parseDeveloper(await rootBundle.loadString('assets/update.json'));
  } catch (_) {
    return '';
  }
}

// Not translated: for whoever reads the log.
String get platformName => Platform.isAndroid
    ? 'Android'
    : Platform.isIOS
        ? 'iOS'
        : Platform.operatingSystem;

/// Debug log is open: a shake while it is opens no second one (shake.dart).
bool debugLogOpen = false;

/// Opens the log, once. [backend]: "demo", "Signal", "not linked yet" (never the
/// number). [call]: the call into core, for Send to developer; null (the demo, or
/// before linking) hides it. [shakeOff]: a shake opened it, and this turns
/// that off.
Future<void> showDebugLog(BuildContext context, {required String backend, Future<dynamic> Function(String, [Json])? call, VoidCallback? shakeOff}) async {
  if (debugLogOpen) return;
  debugLogOpen = true;
  try {
    final developer = call == null ? '' : await loadDeveloper();
    if (!context.mounted) return;
    await Navigator.of(context)
        .push(MaterialPageRoute<void>(builder: (_) => DebugLogScreen(backend: backend, developer: developer, call: call, shakeOff: shakeOff)));
  } finally {
    debugLogOpen = false;
  }
}

/// Settings → Debug log with an account (or the demo) open. The demo sends
/// nothing: no Send to developer there.
Future<void> showAccountDebugLog(BuildContext context, GuildStore store, {VoidCallback? shakeOff}) =>
    // Not translated: the log's own words.
    showDebugLog(context, backend: store.demo ? 'demo' : 'Signal', call: store.demo ? null : store.guild.call, shakeOff: shakeOff);

class DebugLogScreen extends StatefulWidget {
  const DebugLogScreen({super.key, required this.backend, this.developer = '', this.call, this.source = const NativeLog(), this.share, this.shakeOff});

  final String backend;
  final String developer;
  final Future<dynamic> Function(String, [Json])? call;
  final LogSource source;

  /// Opened by a shake: it says so, with this to turn shaking off.
  final VoidCallback? shakeOff;

  /// The share sheet (tests replace it).
  final Future<void> Function(String path)? share;

  @override
  State<DebugLogScreen> createState() => _DebugLogScreenState();
}

class _DebugLogScreenState extends State<DebugLogScreen> {
  Json? info;
  bool busy = false;

  /// Shaking was turned off from here.
  bool shakeOff = false;

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    Json v;
    try {
      v = await widget.source.info(40);
    } catch (e) {
      v = {'on': false, 'bytes': 0, 'tail': ''};
    }
    if (mounted) setState(() => info = v);
  }

  void _say(String text) {
    if (!mounted) return;
    ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text(text), backgroundColor: Palette.input));
  }

  Future<void> _busy(Future<void> Function() f) async {
    if (busy) return;
    setState(() => busy = true);
    try {
      await f();
    } catch (e) {
      _say(Pure.debugLogFailed('$e'));
    } finally {
      if (mounted) setState(() => busy = false);
    }
  }

  /// Asks question [which] ("send", "share", "clear") from Pure.debugLogWords.
  Future<bool> _ask(String which) async {
    final q = (Pure.debugLogWords[which] as Map).cast<String, dynamic>();
    return await showDialog<bool>(
          context: context,
          builder: (ctx) => AlertDialog(
            scrollable: true,
            title: Text(q['title'] as String),
            content: Text(q['body'] as String),
            actions: [
              TextButton(onPressed: () => Navigator.pop(ctx, false), child: Text(Pure.button('cancel'))),
              FilledButton(
                style: q['danger'] == true ? FilledButton.styleFrom(backgroundColor: Palette.danger) : null,
                onPressed: () => Navigator.pop(ctx, true),
                child: Text(q['action'] as String),
              ),
            ],
          ),
        ) ==
        true;
  }

  Future<void> _share() async {
    if (!await _ask('share')) return;
    await _busy(() async {
      final path = await widget.source.export(await NativeFiles.tempDir(), widget.backend);
      await (widget.share ?? (p) => NativeFiles.share(p, 'text/plain'))(path);
    });
  }

  Future<void> _copy() => _busy(() async {
        await copyText(await widget.source.report(widget.backend, copyBytes), Pure.debugLogWords['copied'] as String, _say, what: Copying.text);
      });

  Future<void> _clear() async {
    if (!await _ask('clear')) return;
    await _busy(() async {
      await widget.source.clear();
      await _load();
    });
  }

  Future<void> _send() async {
    if (!await _ask('send')) return;
    await _busy(() async {
      try {
        await widget.call!('debug_log_send', {
          'developer': widget.developer,
          'dir': await NativeFiles.tempDir(),
          'backend': widget.backend,
          'platform': platformName,
        });
      } catch (e) {
        _say(Pure.debugLogNotSent('$e'));
        return;
      }
      _say(Pure.debugLogWords['sent'] as String);
    });
  }

  @override
  Widget build(BuildContext context) {
    final v = info;
    final on = v?['on'] == true;
    final tail = (v?['tail'] as String? ?? '').trimRight();
    final canSend = widget.call != null && widget.developer.isNotEmpty;
    return Scaffold(
      appBar: AppBar(title: Text(_page['title'] as String)),
      body: v == null
          ? const Center(child: CircularProgressIndicator())
          : ListView(padding: const EdgeInsets.all(16), children: [
              if (widget.shakeOff != null) ...[
                // Why it opened, and the way to stop it where it happened
                // (before linking there's no Settings).
                Row(children: [
                  Icon(Icons.vibration_rounded, size: 18, color: Palette.muted),
                  const SizedBox(width: 8),
                  Expanded(
                    child: Text(shakeOff ? Pure.debugLogWords['shake_off'] as String : _page['shaken'] as String,
                        style: TextStyle(color: Palette.muted, fontSize: 13)),
                  ),
                  if (!shakeOff)
                    TextButton(
                      onPressed: () {
                        widget.shakeOff!();
                        setState(() => shakeOff = true);
                      },
                      child: Text(_page['turn_off'] as String),
                    ),
                ]),
                const SizedBox(height: 8),
              ],
              Text(_page['about'] as String, style: TextStyle(color: Palette.text)),
              const SizedBox(height: 4),
              Text(on ? Pure.sizeText((v['bytes'] as num?)?.toInt() ?? 0) : _page['off'] as String, style: TextStyle(color: Palette.muted, fontSize: 13)),
              const SizedBox(height: 12),
              Container(
                key: const Key('debug-log-tail'),
                padding: const EdgeInsets.all(10),
                decoration: BoxDecoration(color: Palette.input, borderRadius: BorderRadius.circular(6)),
                constraints: const BoxConstraints(maxHeight: 320),
                child: SingleChildScrollView(
                  reverse: true,
                  child: SelectableText(tail.isEmpty ? _page['empty'] as String : tail, style: TextStyle(color: Palette.text, fontFamily: 'monospace', fontSize: 11, height: 1.3)),
                ),
              ),
              const SizedBox(height: 12),
              Text(logNote, style: TextStyle(color: Palette.muted, fontSize: 13)),
              const SizedBox(height: 12),
              Wrap(spacing: 8, runSpacing: 8, children: [
                FilledButton.icon(onPressed: busy || !on ? null : _share, icon: const Icon(Icons.share_outlined), label: Text((Pure.debugLogWords['share'] as Map)['action'] as String)),
                if (canSend) FilledButton.tonalIcon(onPressed: busy || !on ? null : _send, icon: const Icon(Icons.send_outlined), label: Text((Pure.debugLogWords['send'] as Map)['title'] as String)),
                OutlinedButton.icon(onPressed: busy || !on ? null : _copy, icon: const Icon(Icons.copy_rounded), label: Text(_page['copy'] as String)),
                OutlinedButton.icon(onPressed: busy || !on ? null : _clear, icon: const Icon(Icons.delete_outline_rounded), label: Text((Pure.debugLogWords['clear'] as Map)['action'] as String)),
              ]),
              if (busy) const Padding(padding: EdgeInsets.only(top: 12), child: LinearProgressIndicator()),
            ]),
    );
  }
}

