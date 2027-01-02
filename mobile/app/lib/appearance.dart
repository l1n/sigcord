import 'dart:convert';
import 'dart:io';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'pure.dart';
import 'theme.dart';

/// Settings → Appearance: Discord's four themes, Nested (ours, from the
/// logo), and "Sync with the system". The choice belongs to this device:
/// it's kept in appearance.json beside the app's data (the file and words
/// the desktop uses), read before the first frame, and applied at once.
class Appearance with WidgetsBindingObserver {
  Appearance._();
  static final instance = Appearance._();

  /// In the order the picker shows them.
  static const choices = ['system', 'light', 'ash', 'dark', 'onyx', 'nested', 'nested-light'];

  String _choice = defaultPalette.id;
  File? _file;
  bool _observing = false;

  String get choice => _choice;

  /// The theme a choice shows. A dark system gets Discord's Dark, as
  /// Discord's own sync does.
  static SigPalette resolve(String choice, Brightness system) {
    if (choice == 'system') return system == Brightness.dark ? darkPalette : lightPalette;
    return paletteById(choice) ?? defaultPalette;
  }

  /// The saved choice from [file] (the app's own look when there's none,
  /// or it can't be read). Null keeps choices in memory only.
  void load(File? file) {
    _file = file;
    _choice = defaultPalette.id;
    try {
      final v = jsonDecode(file!.readAsStringSync());
      final t = v is Map ? v['theme'] : null;
      if (t is String && choices.contains(t)) _choice = t;
    } catch (_) {}
    if (!_observing) {
      WidgetsBinding.instance.addObserver(this);
      _observing = true;
    }
    _apply();
  }

  /// Picks a theme: saved, and every screen redrawn in it.
  void choose(String choice) {
    if (!choices.contains(choice)) return;
    _choice = choice;
    final f = _file;
    if (f != null) {
      try {
        f.parent.createSync(recursive: true);
        f.writeAsStringSync(jsonEncode({'theme': choice}));
      } catch (e) {
        debugPrint("couldn't save the theme: $e");
      }
    }
    _apply();
  }

  @override
  void didChangePlatformBrightness() {
    if (_choice == 'system') _apply();
  }

  void _apply() {
    final p = resolve(_choice, WidgetsBinding.instance.platformDispatcher.platformBrightness);
    if (identical(p, Palette.theme)) return;
    if (Palette.wear(p)) rebuildAll();
  }

  /// Widgets read Palette as they build, and most don't otherwise depend
  /// on anything that changed: rebuild them all (the app's theme too).
  static void rebuildAll() {
    void mark(Element e) {
      e.markNeedsBuild();
      e.visitChildren(mark);
    }

    WidgetsBinding.instance.rootElement?.visitChildren(mark);
  }
}

/// The picker: a swatch per choice, each a small picture of the app in
/// that theme.
Future<void> showAppearanceSettings(BuildContext context) => showModalBottomSheet<void>(
      context: context,
      isScrollControlled: true,
      useSafeArea: true,
      builder: (_) => const SafeArea(child: SingleChildScrollView(child: AppearancePicker())),
    );

class AppearancePicker extends StatelessWidget {
  const AppearancePicker({super.key});

  static String label(String choice) =>
      (Pure.settingsWords['themes'] as List).cast<List<dynamic>>().firstWhere((t) => t[0] == choice)[1] as String;

  @override
  Widget build(BuildContext context) {
    final now = Appearance.instance.choice;
    return Padding(
      padding: const EdgeInsets.fromLTRB(20, 20, 20, 24),
      child: Column(crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: [
        Text(Pure.settingsWords['appearance'] as String, style: TextStyle(fontSize: 19, fontWeight: FontWeight.w800, color: Palette.header)),
        const SizedBox(height: 6),
        Text(Pure.settingsWords['about_themes'] as String,
            style: TextStyle(color: Palette.muted, height: 1.35)),
        const SizedBox(height: 18),
        Wrap(spacing: 10, runSpacing: 14, children: [
          for (final c in Appearance.choices) _Swatch(choice: c, on: c == now),
        ]),
      ]),
    );
  }
}

class _Swatch extends StatelessWidget {
  const _Swatch({required this.choice, required this.on});
  final String choice;
  final bool on;

  @override
  Widget build(BuildContext context) {
    final label = AppearancePicker.label(choice);
    return Semantics(
      button: true,
      selected: on,
      label: choice == 'system' ? Pure.settingsWords['sync'] as String : label,
      excludeSemantics: true,
      onTap: () => Appearance.instance.choose(choice),
      child: InkWell(
        key: ValueKey('theme-$choice'),
        borderRadius: BorderRadius.circular(12),
        onTap: () => Appearance.instance.choose(choice),
        child: SizedBox(
          width: 76,
          child: Column(children: [
            Stack(clipBehavior: Clip.none, children: [
              Container(
                padding: const EdgeInsets.all(2),
                decoration: BoxDecoration(
                  borderRadius: BorderRadius.circular(12),
                  border: Border.all(color: on ? Palette.accent : Colors.transparent, width: 2),
                ),
                child: ClipRRect(borderRadius: BorderRadius.circular(9), child: _Preview(choice)),
              ),
              if (on)
                Positioned(
                  top: -6,
                  right: -6,
                  child: Container(
                    width: 20,
                    height: 20,
                    decoration:
                        BoxDecoration(color: Palette.accent, shape: BoxShape.circle, border: Border.all(color: Palette.current.modal, width: 2)),
                    child: Icon(Icons.check_rounded, size: 12, color: Palette.onAccent),
                  ),
                ),
            ]),
            const SizedBox(height: 4),
            Text(label, style: TextStyle(fontSize: 12.5, color: on ? Palette.header : Palette.muted, fontWeight: on ? FontWeight.w600 : null)),
          ]),
        ),
      ),
    );
  }
}

/// 64×44: Sync is half Light, half Dark.
class _Preview extends StatelessWidget {
  const _Preview(this.choice);
  final String choice;

  @override
  Widget build(BuildContext context) {
    if (choice != 'system') return _Mini(paletteById(choice)!);
    return const SizedBox(
      width: 64,
      height: 44,
      child: Row(children: [
        ClipRect(child: Align(alignment: Alignment.centerLeft, widthFactor: 0.5, child: _Mini(lightPalette))),
        ClipRect(child: Align(alignment: Alignment.centerRight, widthFactor: 0.5, child: _Mini(darkPalette))),
      ]),
    );
  }
}

/// The app in little: the rail, the channel list, and a chat with a few
/// lines, a mention and the composer. Nested's panes are frames.
class _Mini extends StatelessWidget {
  const _Mini(this.p);
  final SigPalette p;

  @override
  Widget build(BuildContext context) {
    final o = p.outline;
    Widget line(double w, Color c) => Container(width: w, height: 3, decoration: BoxDecoration(color: c, borderRadius: BorderRadius.circular(2)));
    Widget dot(Color c) => Container(width: 5, height: 5, decoration: BoxDecoration(color: c, shape: BoxShape.circle));
    BoxDecoration pane(Color c) =>
        BoxDecoration(color: c, borderRadius: o == null ? null : BorderRadius.circular(3), border: o == null ? null : Border.all(color: o));
    return Container(
      width: 64,
      height: 44,
      color: p.rail,
      padding: EdgeInsets.all(o == null ? 0 : 2),
      child: Row(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        SizedBox(
          width: o == null ? 9 : 6,
          child: Padding(
            padding: const EdgeInsets.only(top: 4),
            child: Column(children: [dot(p.accent), const SizedBox(height: 3), dot(p.sidebar)]),
          ),
        ),
        if (o != null) const SizedBox(width: 2),
        Container(
          width: 15,
          padding: const EdgeInsets.all(3),
          decoration: pane(p.sidebar),
          child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
            line(8, p.muted),
            const SizedBox(height: 3),
            Container(
              height: 4,
              decoration: BoxDecoration(
                  color: p.selected, borderRadius: BorderRadius.circular(1), border: p.ring == null ? null : Border.all(color: p.ring!, width: 0.5)),
            ),
          ]),
        ),
        if (o != null) const SizedBox(width: 2),
        Expanded(
          child: Container(
            padding: const EdgeInsets.all(4),
            decoration: pane(p.chat),
            child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
              line(14, p.header),
              const SizedBox(height: 3),
              line(22, p.text),
              const SizedBox(height: 3),
              Row(children: [
                Container(width: 2, height: 5, color: p.mentionBar),
                Container(width: 18, height: 5, color: p.mentionBar.withAlpha(0x40)),
              ]),
              const Spacer(),
              Container(
                height: 6,
                decoration: BoxDecoration(color: p.input, borderRadius: BorderRadius.circular(2), border: o == null ? null : Border.all(color: o)),
              ),
            ]),
          ),
        ),
      ]),
    );
  }
}
