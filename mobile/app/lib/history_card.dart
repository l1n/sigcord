// The card about older messages coming in after linking, or that Signal
// unlinked this phone: over the chat until it's over, or dismissed. What it
// says, its percentages and when it changes are core's
// (guild_core::history_progress); this draws it.

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'admin.dart' show confirm;
import 'theme.dart';

class HistoryCard extends StatefulWidget {
  const HistoryCard({super.key, required this.call, required this.changes, required this.onLinkAgain, this.onImport});
  final Future<dynamic> Function(String method, [Map<String, dynamic> args]) call;
  final Stream<Map<String, dynamic>> changes;

  /// Unlinked and ready to link: stop, and start over.
  final Future<void> Function() onLinkAgain;

  /// Open the import screen (backup_import.dart).
  final VoidCallback? onImport;

  @override
  State<HistoryCard> createState() => _HistoryCardState();
}

class _HistoryCardState extends State<HistoryCard> with WidgetsBindingObserver {
  final _words = ScrollController();
  Map<String, dynamic>? card;
  bool pressed = false;
  late final StreamSubscription<Map<String, dynamic>> sub;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    sub = widget.changes.where((c) => c['type'] == 'history_card').listen((_) => _load());
    // As it is now: it may have ended before anyone listened.
    _load();
  }

  @override
  void dispose() {
    sub.cancel();
    WidgetsBinding.instance.removeObserver(this);
    _words.dispose();
    super.dispose();
  }

  // The keyboard came or went: a Scaffold's body isn't told how much.
  @override
  void didChangeMetrics() => setState(() {});

  Future<void> _load() async {
    try {
      final c = await widget.call('history_card');
      if (mounted) setState(() => card = (c as Map?)?.cast<String, dynamic>());
    } catch (_) {
      // The session has gone; so has this, soon.
    }
  }

  Future<void> _press(String what) async {
    if (what == 'import_backup') return widget.onImport?.call();
    if (what == 'stop_import') {
      await widget.call('stop_import').catchError((_) => null);
      return;
    }
    if (what != 'link_again') {
      await widget.call('history_card_dismiss').catchError((_) => null);
      return;
    }
    final ask = await widget.call('link_again_ask') as Map;
    if (!mounted) return;
    if (!await confirm(context, ask['title'] as String, ask['body'] as String, ask['action'] as String, danger: ask['danger'] == true)) return;
    if (!mounted) return;
    setState(() => pressed = true);
    try {
      await widget.call('link_again');
      await widget.onLinkAgain();
    } catch (e) {
      if (mounted) ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text('$e')));
    }
    if (mounted) setState(() => pressed = false);
  }

  @override
  Widget build(BuildContext context) {
    final c = card;
    if (c == null) return const SizedBox.shrink();
    final failed = c['failed'] == true;
    final percent = c['percent'] as String?;
    final buttons = (c['buttons'] as List).cast<Map>();
    final running = c['busy'] == true || c['fraction'] != null;
    // Large text, or the keyboard up: the words scroll past a third of what's
    // left of the screen, so the bar and buttons stay in sight; the whole
    // card past 3/5, where even those don't fit.
    final view = View.of(context);
    final room = MediaQuery.sizeOf(context).height - view.viewInsets.bottom / view.devicePixelRatio;
    return ConstrainedBox(
      constraints: BoxConstraints(maxHeight: room * 0.6),
      child: SingleChildScrollView(
        child: Container(
          width: double.infinity,
          margin: const EdgeInsets.fromLTRB(12, 8, 12, 4),
          padding: const EdgeInsets.fromLTRB(14, 12, 14, 12),
          decoration: BoxDecoration(
            color: Palette.on(context).sidebar,
            borderRadius: BorderRadius.circular(12),
            border: Border.all(color: failed ? Palette.danger : Palette.on(context).divider),
          ),
          child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
            // Read as one, and again only when `spoken` changes: each
            // quarter, not each percent.
            Semantics(
              container: true,
              liveRegion: true,
              label: c['spoken'] as String,
              child: ExcludeSemantics(
                child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                  ConstrainedBox(
                    constraints: BoxConstraints(maxHeight: room * 0.35),
                    // Its thumb shows only where there's more to read.
                    child: Scrollbar(
                      controller: _words,
                      thumbVisibility: true,
                      child: SingleChildScrollView(
                        controller: _words,
                        child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                        Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
                          Expanded(child: Text(c['title'] as String, style: TextStyle(color: Palette.header, fontSize: 15, fontWeight: FontWeight.w700))),
                          if (percent != null) ...[
                            const SizedBox(width: 12),
                            Text(percent, style: TextStyle(color: Palette.muted, fontSize: 14, fontFeatures: const [FontFeature.tabularFigures()])),
                          ],
                        ]),
                        const SizedBox(height: 4),
                        Text(c['detail'] as String, style: TextStyle(color: Palette.muted, fontSize: 13, height: 1.35)),
                        ]),
                      ),
                    ),
                  ),
                  if (running) ...[
                    const SizedBox(height: 10),
                    ClipRRect(
                      borderRadius: BorderRadius.circular(3),
                      child: LinearProgressIndicator(
                        value: (c['fraction'] as num?)?.toDouble(),
                        minHeight: 6,
                        color: Palette.blurple,
                        backgroundColor: Palette.divider,
                      ),
                    ),
                  ],
                ]),
              ),
            ),
            if (buttons.isNotEmpty) ...[
              const SizedBox(height: 8),
              Wrap(spacing: 8, children: [
                for (final b in buttons)
                  if (b['do'] == 'link_again')
                    FilledButton(
                      style: FilledButton.styleFrom(backgroundColor: Palette.blurple),
                      onPressed: pressed ? null : () => _press('link_again'),
                      child: Text(b['label'] as String),
                    )
                  else
                    TextButton(style: TextButton.styleFrom(foregroundColor: Palette.text), onPressed: pressed ? null : () => _press(b['do'] as String), child: Text(b['label'] as String)),
              ]),
            ],
          ]),
        ),
      ),
    );
  }
}
