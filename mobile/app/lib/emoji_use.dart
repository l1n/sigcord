// Recent emoji and quick reactions (see DESIGN.md, Recent emoji and quick
// reactions). The core counts the reactions we add and the emoji we send;
// the picker's Frequently Used comes from there. The quick reactions are
// the account's own from Signal, else Signal's defaults, or ones chosen
// here in Customize reactions: the long-press row, the double tap (the
// first of them) and a call's reaction bar all use them, as on the desktop.

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'emoji.dart';
import 'pure.dart';
import 'store.dart';
import 'theme.dart';

/// Signal's quick reactions, until the core says what the account's are
/// (DEFAULT_REACTIONS, asked of core).
List<String> get defaultQuickReactions => (Pure.limits['quick_reactions'] as List).cast<String>();

/// One session's quick reactions, as the core last said.
class QuickReactions {
  List<String> emoji = defaultQuickReactions;

  /// 'signal' (the account's own), 'here' (chosen on this device) or
  /// 'default' (Signal's).
  String source = 'default';

  /// A call's bar: the same, less any that's a soundboard sound.
  List<String> call = defaultQuickReactions;

  Future<void> refresh(Future<dynamic> Function(String, [Map<String, dynamic>]) call_) async {
    try {
      final q = (await call_('quick_reactions') as Map).cast<String, dynamic>();
      emoji = (q['emoji'] as List).cast<String>();
      source = q['source'] as String? ?? 'default';
      call = ((await call_('call_reactions')) as List).cast<String>();
    } catch (_) {
      // Keep what we had: a quick reaction is never worth a notice.
    }
  }
}

final _quick = Expando<QuickReactions>();

/// [store]'s quick reactions, read from the core on the first ask and
/// again whenever Signal's account record may have changed.
QuickReactions quickReactionsOf(GuildStore store) {
  final have = _quick[store];
  if (have != null) return have;
  final q = _quick[store] = QuickReactions();
  try {
    final guild = store.guild;
    unawaited(q.refresh(guild.call));
    guild.changes.where((c) => c['type'] == 'servers').listen((_) => unawaited(q.refresh(guild.call)));
  } catch (_) {
    // A widget test's stand-in store has no core: Signal's defaults.
  }
  return q;
}

/// Set [store]'s quick reactions without the core (widget tests).
@visibleForTesting
void setQuickReactionsFor(GuildStore store, List<String> emoji, {String source = 'signal'}) {
  _quick[store] = QuickReactions()
    ..emoji = emoji
    ..source = source
    ..call = emoji;
}

/// Frequently Used for the picker, best first: standard emoji, and the
/// open server's own in it. Empty if the core can't say.
Future<List<Json>> recentEmojiOf(GuildStore store) async {
  try {
    final server = store.isHome ? null : store.serverId;
    return ((await store.guild.call('recent_emoji', {if (server != null) 'server': server})) as List).cast<Json>();
  } catch (_) {
    return const [];
  }
}

/// Signal's Customize reactions: tap a slot, then the emoji for it; Reset
/// goes back to the account's own (or Signal's defaults); Save keeps them.
Future<void> showCustomizeReactions(BuildContext context, GuildStore store) async {
  await store.loadCatalog();
  if (!context.mounted) return;
  final q = quickReactionsOf(store);
  await q.refresh(store.guild.call);
  if (!context.mounted) return;
  await Navigator.of(context).push(MaterialPageRoute<void>(builder: (_) => CustomizeReactions(store: store, initial: q.emoji, source: q.source)));
}

class CustomizeReactions extends StatefulWidget {
  const CustomizeReactions({super.key, required this.store, required this.initial, required this.source});
  final GuildStore store;
  final List<String> initial;
  final String source;

  @override
  State<CustomizeReactions> createState() => _CustomizeReactionsState();
}

class _CustomizeReactionsState extends State<CustomizeReactions> {
  late List<String> slots = [...widget.initial];
  int selected = 0;

  /// Into the chosen slot; one already in another slot swaps over, so all
  /// six stay different. Then on to the next.
  void _pick(String e) => setState(() {
        final other = slots.indexOf(e);
        if (other >= 0) {
          slots[other] = slots[selected];
        }
        slots[selected] = e;
        selected = (selected + 1) % slots.length;
      });

  Future<void> _save(String method, [Map<String, dynamic> params = const {}]) async {
    final store = widget.store;
    try {
      await store.guild.call(method, params);
      await quickReactionsOf(store).refresh(store.guild.call);
      if (mounted) Navigator.of(context).pop();
    } catch (e) {
      store.showNotice('$e');
    }
  }

  @override
  Widget build(BuildContext context) {
    final store = widget.store;
    final categories = store.emojiCategories;
    final from = switch (widget.source) {
      'signal' => 'From your Signal account.',
      'here' => 'Chosen on this phone.',
      _ => "Signal's defaults.",
    };
    return DefaultTabController(
      length: categories.length,
      child: Scaffold(
        backgroundColor: Palette.chat,
        appBar: AppBar(
          title: const Text('Customize reactions'),
          actions: [TextButton(key: const ValueKey('quick-reset'), onPressed: () => _save('reset_quick_reactions'), child: const Text('Reset'))],
        ),
        body: Column(children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 12, 16, 8),
            child: Text('Tap a reaction, then the emoji to put in its place.', style: TextStyle(color: Palette.muted)),
          ),
          Row(mainAxisAlignment: MainAxisAlignment.spaceEvenly, children: [
            for (var i = 0; i < slots.length; i++)
              Semantics(button: true, selected: i == selected, child: InkWell(
                key: ValueKey('quick-slot-$i'),
                customBorder: const CircleBorder(),
                onTap: () => setState(() => selected = i),
                child: Container(
                  width: 48,
                  height: 48,
                  alignment: Alignment.center,
                  decoration: BoxDecoration(
                    shape: BoxShape.circle,
                    color: Palette.rail,
                    border: Border.all(color: i == selected ? Palette.blurple : Colors.transparent, width: 2),
                  ),
                  child: EmojiGlyph(slots[i], store: store, size: 28),
                ),
              )),
          ]),
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 10, 16, 4),
            child: Text(
              "$from Saved on this phone only: sigcord can't change the list Signal keeps for your account yet, and a change there takes over again.",
              style: TextStyle(fontSize: 12, color: Palette.muted),
            ),
          ),
          TabBar(
            isScrollable: true,
            tabAlignment: TabAlignment.start,
            dividerColor: Palette.divider,
            indicatorColor: Palette.blurple,
            labelColor: Palette.header,
            unselectedLabelColor: Palette.muted,
            tabs: [for (final c in categories) Tab(height: 40, text: Pure.emojiCategory(c))],
          ),
          Expanded(
            child: TabBarView(children: [
              for (final c in categories)
                GridView.builder(
                  padding: const EdgeInsets.all(8),
                  gridDelegate: const SliverGridDelegateWithMaxCrossAxisExtent(maxCrossAxisExtent: 48),
                  itemCount: store.catalogIn(c).length,
                  itemBuilder: (context, i) {
                    final e = store.catalogIn(c)[i];
                    return Semantics(button: true, child: InkWell(
                      borderRadius: BorderRadius.circular(8),
                      onTap: () => _pick(e['emoji'] as String),
                      child: Center(child: TwemojiImage(files: e['files'] as List?, size: 30, text: e['emoji'] as String)),
                    ));
                  },
                ),
            ]),
          ),
          SafeArea(
            top: false,
            child: Padding(
              padding: const EdgeInsets.all(12),
              child: SizedBox(
                width: double.infinity,
                child: FilledButton(
                  key: const ValueKey('quick-save'),
                  onPressed: () => _save('set_quick_reactions', {'emoji': slots}),
                  child: const Text('Save'),
                ),
              ),
            ),
          ),
        ]),
      ),
    );
  }
}
