// From "which other screen" to linked: what the person is doing, what comes
// from Signal, and which step that leaves them at. The steps and their words
// are core's (guild_core::entry), and so is how long a code is shown
// (guild_core::linking).

import 'dart:async';
import 'dart:io';
import 'dart:ui' as ui;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:qr_flutter/qr_flutter.dart';

import '../attachments.dart';
import '../debug_log.dart' show NativeLog, describeError;
import '../link_native.dart';
import '../pure.dart';
import 'look.dart';
import 'view.dart';

/// How it ended: linked, given up on, off to the demo, or linked but with
/// the account still to be opened.
enum LinkEnd { linked, left, demo, reopen }

class LinkFlow extends StatefulWidget {
  const LinkFlow({super.key, required this.call, required this.changes, this.demo = false, this.at = 'which', this.menu = const []});
  final Future<dynamic> Function(String method, [Map<String, dynamic> args]) call;
  final Stream<Map<String, dynamic>> changes;

  /// This build offers the demo.
  final bool demo;

  /// The step it starts at.
  final String at;

  /// The corner's, on every step.
  final List<EntryMenuItem> menu;

  @override
  State<LinkFlow> createState() => LinkFlowState();
}

/// The steps with a code on them, or one to send.
const _coded = {'computer_send', 'photo_take', 'other_phone'};

class LinkFlowState extends State<LinkFlow> with WidgetsBindingObserver {
  late String at = widget.at;
  String? way;
  bool signal = true;
  String? name;
  bool history = false;

  /// Why Signal didn't open, or didn't get the code.
  String? error;

  /// Core is showing codes.
  bool linking = false;
  String? url;
  int? until;

  /// The end of the code they took along (in a photo, or sent), and when
  /// the one on the screen came, with the end of the one before it.
  int? taken;
  DateTime _came = DateTime.now();
  int? _before;

  /// What to do with the next code, a brand new one.
  void Function(String url, int until)? _withNext;

  /// The phone said yes: what core says until the account opens.
  String? settingUp;
  bool linked = false;
  bool leaving = false;
  late final StreamSubscription<Map<String, dynamic>> sub;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    sub = widget.changes.listen(_heard);
    _lookForSignal();
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    sub.cancel();
    LinkNative.hold(false).ignore();
    super.dispose();
  }

  Future<void> _lookForSignal() async {
    final here = await LinkNative.signal();
    if (mounted && here != signal) setState(() => signal = here);
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state != AppLifecycleState.resumed) return;
    _lookForSignal();
    // Asleep in between: whatever is on the screen may be long dead. Core
    // listens to the last ones on, as the phone's yes may be among what came
    // meanwhile.
    if (!linking || settingUp != null || (until ?? 0) >= DateTime.now().millisecondsSinceEpoch) return;
    setState(() => url = null);
    _fresh();
  }

  void _heard(Map<String, dynamic> c) {
    if (!mounted) return;
    switch (c['type']) {
      case 'link_url':
        setState(() {
          _before = until;
          _came = DateTime.now();
          url = c['url'] as String;
          until = c['until'] as int;
          if (at == 'offline') at = _screen['then'] as String;
        });
        final then = _withNext;
        _withNext = null;
        then?.call(url!, until!);
      case 'link_offline':
        setState(() {
          url = null;
          _withNext = null;
          // Not over a choice being made, or help being read.
          if (_coded.contains(at) || at == way) at = 'offline';
        });
      case 'link_registered':
        setState(() {
          url = null;
          settingUp = c['text'] as String;
          history = c['history'] == true;
          at = 'hello';
        });
      case 'link_name':
        setState(() => name = c['name'] as String);
      case 'linked':
        setState(() => linked = true);
      case 'error':
        LinkNative.hold(false).ignore();
        setState(() {
          linking = false;
          url = null;
          settingUp = null;
          _withNext = null;
          at = Pure.entryAfter(c['trouble'] as String? ?? 'other');
        });
    }
  }

  void _start() {
    linking = true;
    LinkNative.hold(true).ignore();
    // Not translated: what Signal lists this device as, on the other ones too.
    widget.call('link', {'device_name': 'sigcord (${Platform.operatingSystem})'}).catchError((Object e) {
      NativeLog.log(1, 'link', describeError(e, null));
      _heard({'type': 'error', 'trouble': 'other'});
      return null;
    });
  }

  void _fresh() {
    if (!linking) return _start();
    widget.call('link_fresh').ignore();
  }

  void _to(String next) {
    setState(() {
      error = null;
      // The one in the photo: if this one only just came, they had the last.
      if (next == 'photo_point' && at == 'photo_take') {
        taken = _before != null && DateTime.now().difference(_came) < const Duration(seconds: 8) ? _before : until;
      }
      at = next;
      way = switch (next) {
        'computer_send' || 'computer_point' => 'computer_point',
        'photo_take' || 'photo_point' => 'photo_point',
        'other_phone' => 'other_phone',
        _ => way,
      };
    });
    if (_coded.contains(next) && !linking) _start();
  }

  void go(Map<String, dynamic> g) {
    final next = g['at'] as String?;
    switch (g['do']) {
      case 'to':
        _to(next!);
      case 'demo':
        _leave(LinkEnd.demo);
      case 'send_code':
        _send(next!, toSignal: true);
      case 'share_picture':
        _send(next!, toSignal: false);
      case 'open_signal':
        _openSignal();
      case 'new_code':
        // Once linking has ended, starting it again asks for one.
        final was = linking;
        _to(next!);
        if (was) _fresh();
      case 'try_now':
        _fresh();
      case 'get_signal':
        NativeFiles.openUrl(g['url'] as String);
      case 'enter':
        Navigator.of(context).pop(LinkEnd.linked);
      case 'reopen':
        Navigator.of(context).pop(LinkEnd.reopen);
    }
  }

  Future<void> _openSignal() async {
    try {
      if (!await LinkNative.open(Pure.entryWords['opens'] as String)) _noSignal();
    } catch (e) {
      _didnt('not_opened', e);
    }
  }

  /// Said, and in the debug log: a button that does nothing tells nobody
  /// anything.
  void _didnt(String what, Object e) {
    NativeLog.log(1, 'link', '$what: ${LinkNative.why(e)}');
    if (mounted) setState(() => error = '${Pure.entryWords[what]} ${LinkNative.why(e)}');
  }

  void _noSignal() {
    if (!mounted) return;
    setState(() {
      signal = false;
      at = 'no_signal';
    });
  }

  /// A brand new code, so it has its whole minute and a half, to Signal or
  /// anywhere. To Signal on Android both ways at once: Signal on the
  /// computer shows the picture, sigcord there reads the text. iOS's
  /// sheet hands Signal one thing: the text.
  void _send(String next, {required bool toSignal}) {
    setState(() {
      error = null;
      _withNext = (url, until) => _share(url, until, next, toSignal).catchError((Object e) => _didnt('not_shared', e));
    });
    _fresh();
  }

  Future<void> _share(String url, int until, String next, bool toSignal) async {
    final picture = toSignal && LinkNative.iphone ? null : await _picture(url, toSignal);
    final text = toSignal ? Pure.linkStamped(url, until) : null;
    final sent = await LinkNative.share(text: text, picture: picture, toSignal: toSignal);
    if (!mounted) return;
    if (sent) {
      taken = until;
      _to(next);
    } else if (toSignal && !LinkNative.iphone) {
      _noSignal();
    }
  }

  /// The code as a picture in the shared folder, with room around it.
  Future<String?> _picture(String url, bool toSignal) async {
    try {
      const side = 1024.0, edge = 96.0;
      final rec = ui.PictureRecorder();
      final canvas = Canvas(rec)..drawColor(const Color(0xFFFFFFFF), BlendMode.src);
      canvas.translate(edge, edge);
      QrPainter(data: url, version: QrVersions.auto).paint(canvas, const Size.square(side - 2 * edge));
      final image = await rec.endRecording().toImage(side.toInt(), side.toInt());
      final png = await image.toByteData(format: ui.ImageByteFormat.png);
      image.dispose();
      final f = File('${await NativeFiles.tempDir()}/sigcord-code.png');
      await f.writeAsBytes(png!.buffer.asUint8List());
      return f.path;
    } catch (e) {
      NativeLog.log(1, 'link', 'no picture of the code: $e');
      // The text goes by itself; alone, the picture has to be there.
      if (!toSignal) rethrow;
      return null;
    }
  }

  void _back() {
    final back = _screen['back'] as String?;
    if (at == 'hello') return;
    // Linked: back is where the account opens.
    if (at == 'not_open') return Navigator.of(context).pop(LinkEnd.reopen);
    if (back == null || back == 'welcome') {
      _leave(LinkEnd.left);
    } else {
      _to(back);
    }
  }

  /// Leaving stops the codes, unless the phone said yes to one first: then
  /// this stays, and `linked` goes on. Asked before the session stops,
  /// which is what comes next.
  Future<void> _leave(LinkEnd end) async {
    if (leaving || settingUp != null) return;
    leaving = true;
    var late = false;
    try {
      late = ((await widget.call('link_cancel')) as Map?)?['linked'] == true;
    } catch (_) {
      // No session to ask: nothing is linking.
    }
    leaving = false;
    if (mounted && !late) Navigator.of(context).pop(end);
  }

  Map<String, dynamic> get _facts => {
        'on': LinkNative.iphone ? 'ios' : 'android',
        'signal': signal,
        'tablet': MediaQuery.sizeOf(context).shortestSide >= 600,
        'demo': widget.demo,
        if (way != null) 'way': way,
        if (name != null) 'name': name,
        'history': history,
      };

  Json get _screen => Pure.entryScreen(at, _facts);

  @override
  Widget build(BuildContext context) => PopScope(
        canPop: false,
        onPopInvokedWithResult: (popped, _) {
          if (!popped) _back();
        },
        child: EntryView(
          screen: _screen,
          onGo: go,
          onBack: _back,
          menu: widget.menu,
          url: url,
          until: taken,
          onOver: () {
            if (at == way && settingUp == null) setState(() => at = 'ran_out');
          },
          busy: at == 'hello' && !linked
              ? settingUp
              : _withNext != null
                  ? Pure.entryWords['getting_code'] as String
                  : null,
          again: settingUp == null ? _fresh : null,
          error: error,
        ),
      );
}
