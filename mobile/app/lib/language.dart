import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'appearance.dart';
import 'notify.dart' show NativeNotify;
import 'pure.dart';
import 'theme.dart';

/// The language the app's words are in (docs/design/languages.md). Core has
/// the words and the choice (guild_core::lang); the phone's native side
/// starts it with the process, before Dart. Here: the phone's languages
/// changing while we're open, Settings' choice, and drawing everything again
/// in the new one.
class AppLanguage with WidgetsBindingObserver {
  AppLanguage._();
  static final instance = AppLanguage._();

  String? _dir;
  String _code = 'en';
  bool _observing = false;

  /// "en", "de": for what draws by language (fonts, a screen reader's voice).
  String get code => _code;

  /// [dir]: where the app keeps its choices.
  void load(String dir) {
    _dir = dir;
    _code = Pure.language(dir)['code'] as String;
    if (!_observing) {
      WidgetsBinding.instance.addObserver(this);
      _observing = true;
    }
  }

  List<String> get _system => [for (final l in WidgetsBinding.instance.platformDispatcher.locales) l.toLanguageTag()];

  @override
  void didChangeLocales(List<Locale>? locales) {
    final dir = _dir;
    // None for a moment on the way out of the background.
    if (dir == null || _system.isEmpty) return;
    _now(Pure.startLanguage(dir, _system));
  }

  /// [choice] from Settings; null goes by the phone's again.
  void choose(String? choice) {
    _now(Pure.chooseLanguage(_dir!, choice, _system));
    // Notifications' buttons and Android's channels, which the phone holds.
    unawaited(NativeNotify.wordsChanged());
  }

  void _now(String code) {
    if (code == _code) return;
    _code = code;
    Pure.forget();
    Appearance.rebuildAll();
  }

  /// What was chosen, and what there is: {choice, choices: [{code, name}]}.
  Map<String, dynamic> get choices => Pure.language(_dir);
}

/// Settings › Language, once there's more than one to choose.
class LanguageTile extends StatelessWidget {
  const LanguageTile({super.key});

  @override
  Widget build(BuildContext context) {
    final now = AppLanguage.instance.choices;
    final all = (now['choices'] as List).cast<Map<String, dynamic>>();
    if (all.length < 2) return const SizedBox.shrink();
    final chosen = all.where((c) => c['code'] == now['choice']).firstOrNull;
    return ListTile(
      key: const ValueKey('settings-language'),
      leading: const Icon(Icons.translate_rounded),
      title: Text(Pure.settingsWords['language'] as String),
      subtitle: Text(chosen?['name'] as String? ?? Pure.settingsWords['system_language'] as String),
      onTap: () {
        final nav = Navigator.of(context)..pop();
        showLanguages(nav.context);
      },
    );
  }
}

Future<void> showLanguages(BuildContext context) => showModalBottomSheet<void>(
      context: context,
      isScrollControlled: true,
      builder: (_) => const SafeArea(child: SingleChildScrollView(child: LanguagePicker())),
    );

class LanguagePicker extends StatelessWidget {
  const LanguagePicker({super.key});

  @override
  Widget build(BuildContext context) {
    final now = AppLanguage.instance.choices;
    Widget row(String? code, String name) => ListTile(
          key: ValueKey('language-${code ?? 'system'}'),
          title: Text(name),
          selected: code == now['choice'],
          trailing: code == now['choice'] ? Icon(Icons.check_rounded, color: Palette.accent) : null,
          onTap: () => AppLanguage.instance.choose(code),
        );
    return Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
      Padding(
        padding: const EdgeInsets.fromLTRB(20, 20, 20, 6),
        child: Text(Pure.settingsWords['language'] as String, style: TextStyle(fontSize: 19, fontWeight: FontWeight.w800, color: Palette.header)),
      ),
      row(null, Pure.settingsWords['system_language'] as String),
      for (final c in (now['choices'] as List).cast<Map<String, dynamic>>()) row(c['code'] as String, c['name'] as String),
    ]);
  }
}
