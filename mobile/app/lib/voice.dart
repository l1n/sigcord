// Voice messages: an inline player for received ones, and hold-to-record
// in the composer. Recording (AAC in .m4a, as Signal's apps send) and
// playback go through the "signal_guilds/audio" channel: Voice.kt on
// Android (MediaRecorder / MediaPlayer), AppDelegate.swift on iOS
// (AVAudioRecorder / AVAudioPlayer). The microphone permission is asked for
// the first time the mic button is held.

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'pure.dart';
import 'store.dart';
import 'theme.dart';
import 'viewed.dart';

class NativeAudio {
  static const _ch = MethodChannel('signal_guilds/audio');

  /// Start recording; the file's path. Null when this press only asked for
  /// the microphone (the user holds again to record). Throws
  /// [PlatformException] "denied" if microphone access is off.
  static Future<String?> record() => _ch.invokeMethod<String>('record');

  /// Stop recording: {path, ms}, or null if nothing was recorded.
  static Future<Map<String, dynamic>?> stopRecord() => _ch.invokeMapMethod<String, dynamic>('stopRecord');

  static Future<void> cancelRecord() => _ch.invokeMethod('cancelRecord');

  /// Play [path] (resuming if it's the one paused): the player's status.
  static Future<AudioStatus> play(String path) async => AudioStatus(await _ch.invokeMapMethod<String, dynamic>('play', {'path': path}));
  static Future<void> pause() => _ch.invokeMethod('pause');
  static Future<void> seek(int ms) => _ch.invokeMethod('seek', {'ms': ms});
  static Future<AudioStatus> status() async => AudioStatus(await _ch.invokeMapMethod<String, dynamic>('status'));
}

class AudioStatus {
  AudioStatus(Map<String, dynamic>? m)
      : playing = m?['playing'] == true,
        position = (m?['position'] as num?)?.toInt() ?? 0,
        duration = (m?['duration'] as num?)?.toInt() ?? 0,
        path = m?['path'] as String? ?? '';
  final bool playing;
  final int position;
  final int duration;
  final String path;
}

/// A voice message: play/pause, progress and duration.
class VoicePlayer extends StatefulWidget {
  const VoicePlayer({super.key, required this.store, required this.a, this.msg});
  final GuildStore store;
  final Json a;

  /// The message it's in: playing someone's tells them (viewed.dart).
  final Json? msg;
  @override
  State<VoicePlayer> createState() => _VoicePlayerState();
}

class _VoicePlayerState extends State<VoicePlayer> {
  String? path;
  bool loading = false;
  bool playing = false;
  int position = 0;
  int duration = 0;
  Timer? _poll;

  @override
  void initState() {
    super.initState();
    if (screenshotFlags.remove('voice')) WidgetsBinding.instance.addPostFrameCallback((_) => _toggle());
  }

  Future<void> _toggle() async {
    if (playing) {
      await NativeAudio.pause();
      _poll?.cancel();
      if (mounted) setState(() => playing = false);
      return;
    }
    setState(() => loading = true);
    try {
      path ??= (await widget.store.localFile(widget.a)).path;
      _apply(await NativeAudio.play(path!));
      unawaited(reportPlayed(widget.store, widget.msg));
      _poll?.cancel();
      _poll = Timer.periodic(const Duration(milliseconds: 200), (_) async {
        final st = await NativeAudio.status();
        if (!mounted) return;
        // Another message took the player, or this one finished.
        if (st.path != path) {
          _poll?.cancel();
          setState(() => playing = false);
          return;
        }
        _apply(st);
        if (!st.playing) _poll?.cancel();
      });
    } catch (e) {
      widget.store.showNotice('Can’t play this voice message: $e');
    } finally {
      if (mounted) setState(() => loading = false);
    }
  }

  void _apply(AudioStatus st) {
    if (!mounted) return;
    setState(() {
      playing = st.playing;
      position = st.playing || st.position > 0 ? st.position : 0;
      if (st.duration > 0) duration = st.duration;
    });
  }

  @override
  void dispose() {
    _poll?.cancel();
    if (playing) NativeAudio.pause();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final progress = duration > 0 ? (position / duration).clamp(0.0, 1.0) : 0.0;
    final bytes = (widget.a['size'] as num?)?.toInt() ?? 0;
    final size = bytes > 0 ? Pure.sizeText(bytes) : '';
    return Padding(
      padding: const EdgeInsets.only(top: 6),
      child: Container(
        constraints: const BoxConstraints(maxWidth: 300),
        padding: const EdgeInsets.fromLTRB(6, 6, 14, 6),
        decoration: BoxDecoration(color: Palette.sidebar, borderRadius: BorderRadius.circular(24), border: Border.all(color: Palette.rail)),
        child: Row(mainAxisSize: MainAxisSize.min, children: [
          Semantics(
            button: true,
            label: playing ? 'Pause voice message' : 'Play voice message',
            child: InkWell(
              customBorder: const CircleBorder(),
              onTap: loading ? null : _toggle,
              child: CircleAvatar(
                radius: 18,
                backgroundColor: Palette.blurple,
                child: loading
                    ? SizedBox(width: 16, height: 16, child: CircularProgressIndicator(strokeWidth: 2, color: Palette.onAccent))
                    : Icon(playing ? Icons.pause_rounded : Icons.play_arrow_rounded, color: Palette.onAccent),
              ),
            ),
          ),
          const SizedBox(width: 10),
          Expanded(
            child: Column(crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: [
              GestureDetector(
                // Tap along the bar to jump there.
                onTapDown: duration <= 0 || path == null
                    ? null
                    : (d) {
                        final box = context.findRenderObject() as RenderBox?;
                        final w = (box?.size.width ?? 200) - 70;
                        final ms = (d.localPosition.dx / w * duration).clamp(0, duration).toInt();
                        NativeAudio.seek(ms);
                        setState(() => position = ms);
                      },
                child: ClipRRect(
                  borderRadius: BorderRadius.circular(3),
                  child: LinearProgressIndicator(
                    value: progress,
                    minHeight: 6,
                    backgroundColor: Palette.input,
                    valueColor: AlwaysStoppedAnimation(Palette.blurple),
                  ),
                ),
              ),
              const SizedBox(height: 5),
              Text(
                duration > 0 ? '${Pure.clock(position)} / ${Pure.clock(duration)}' : 'Voice message · $size',
                style: TextStyle(fontSize: 12, color: Palette.muted, fontFeatures: const [FontFeature.tabularFigures()]),
              ),
            ]),
          ),
        ]),
      ),
    );
  }
}

/// Hold to record, release to send, slide left to cancel. [onState] gets
/// the elapsed time while recording (and whether letting go cancels), then
/// null.
class MicButton extends StatefulWidget {
  const MicButton({super.key, required this.store, required this.onState, this.enabled = true});
  final GuildStore store;
  final void Function(Duration? elapsed, bool cancelling) onState;
  final bool enabled;
  @override
  State<MicButton> createState() => _MicButtonState();
}

class _MicButtonState extends State<MicButton> {
  bool recording = false;
  bool starting = false;
  bool cancelling = false;
  DateTime? _since;
  Timer? _tick;

  Future<void> _start() async {
    if (starting || recording) return;
    starting = true;
    HapticFeedback.mediumImpact();
    try {
      final path = await NativeAudio.record();
      if (path == null) {
        // This press asked for the microphone; the next one records.
        widget.store.showNotice('Microphone on. Hold the mic button to record.');
        return;
      }
      if (!mounted) return;
      setState(() {
        recording = true;
        cancelling = false;
        _since = DateTime.now();
      });
      _tick = Timer.periodic(const Duration(milliseconds: 200), (_) => _report());
      _report();
    } on PlatformException catch (e) {
      widget.store
          .showNotice(e.code == 'denied' ? 'Microphone access is off. Turn it on in Settings to record.' : 'Can’t record: ${e.message}');
    } finally {
      starting = false;
    }
  }

  void _report() {
    if (recording && _since != null) widget.onState(DateTime.now().difference(_since!), cancelling);
  }

  Future<void> _end() async {
    _tick?.cancel();
    if (!recording) return;
    final cancel = cancelling;
    setState(() => recording = false);
    widget.onState(null, false);
    if (cancel) {
      await NativeAudio.cancelRecord();
      return;
    }
    final r = await NativeAudio.stopRecord();
    final ms = (r?['ms'] as num?)?.toInt() ?? 0;
    if (r == null || ms < 600) {
      widget.store.showNotice('Hold the mic button to record a voice message.');
      return;
    }
    await widget.store.sendVoice(r['path'] as String);
  }

  @override
  void dispose() {
    _tick?.cancel();
    if (recording) NativeAudio.cancelRecord();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final on = widget.enabled;
    return Tooltip(
      message: 'Hold to record a voice message',
      child: GestureDetector(
        onTap: on ? () => widget.store.showNotice('Hold the mic button to record, release to send.') : null,
        onLongPressStart: on ? (_) => _start() : null,
        onLongPressMoveUpdate: on
            ? (d) {
                final c = d.offsetFromOrigin.dx < -80;
                if (c != cancelling) {
                  setState(() => cancelling = c);
                  _report();
                }
              }
            : null,
        onLongPressEnd: on ? (_) => _end() : null,
        onLongPressCancel: on ? _end : null,
        child: AnimatedContainer(
          duration: const Duration(milliseconds: 120),
          width: recording ? 52 : 44,
          height: recording ? 52 : 44,
          decoration:
              BoxDecoration(color: recording ? (cancelling ? Palette.muted : Palette.dangerFill) : Colors.transparent, shape: BoxShape.circle),
          child: Icon(Icons.mic_rounded, color: recording ? Colors.white : (on ? Palette.muted : Palette.divider)),
        ),
      ),
    );
  }
}
