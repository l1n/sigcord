// What TalkBack and VoiceOver get to work with (docs/design/
// screen-readers.md): a row or a message as the one stop it is, its words
// core's (guild_core::spoken), and what others do by holding, swiping or
// tapping twice as named actions.

import 'dart:async';

import 'package:flutter/foundation.dart' show defaultTargetPlatform;
import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import 'pure.dart';
import 'store.dart' show Json;

/// [child] read as [words] and nothing else, its pictures, badges and dots
/// left out.
class Said extends StatelessWidget {
  const Said(this.words,
      {super.key,
      required this.child,
      this.button = true,
      this.selected,
      this.onTap,
      this.onMenu,
      this.menuIsTap = false,
      this.actions = const {},
      this.parts = false,
      this.live = false,
      this.stop = true});
  final String words;
  final Widget child;
  final bool button;
  final bool? selected;
  final VoidCallback? onTap;

  /// What holding it opens. Named as an action too: VoiceOver has no way
  /// to hold.
  final VoidCallback? onMenu;

  /// Nothing else is on a tap, so the menu is.
  final bool menuIsTap;
  final Map<String, VoidCallback> actions;

  /// What's inside [child] that isn't left out itself (a file to open, a
  /// poll) is read after it, each as a stop of its own, from [Parts] down.
  final bool parts;

  /// Said as soon as it's there, wherever the reader is.
  final bool live;

  /// False in a list whose own node this one's words belong on.
  final bool stop;

  @override
  Widget build(BuildContext context) {
    final menu = onMenu;
    final named = {
      for (final a in actions.entries) CustomSemanticsAction(label: a.key): a.value,
      if (menu != null && !menuIsTap && stop) CustomSemanticsAction(label: Pure.spoken('menu')): menu,
    };
    return Semantics(
      container: stop,
      excludeSemantics: !parts,
      label: words,
      button: button ? true : null,
      selected: selected,
      liveRegion: live ? true : null,
      onTap: onTap ?? (menuIsTap ? menu : null),
      onTapHint: menuIsTap && menu != null ? Pure.spoken('menu_hint') : null,
      onLongPress: menu,
      onLongPressHint: menu == null ? null : Pure.spoken('menu_hint'),
      // None rather than an empty one, which counts as one and keeps these
      // words off the list's own node.
      customSemanticsActions: named.isEmpty ? null : named,
      child: child,
    );
  }
}

/// A row ([child], which says it works) with a tick: one stop, "Ada,
/// checkbox, on". Merged, as both say whether it works, and apart they'd be
/// a checkbox without a name and a name without its tick.
class Ticked extends StatelessWidget {
  const Ticked(this.on, {super.key, required this.child});
  final bool on;
  final Widget child;

  @override
  Widget build(BuildContext context) => MergeSemantics(child: Semantics(checked: on, enabled: true, child: child));
}

/// Where a stop's own parts begin, inside whatever makes its ink: without
/// it the ink's node takes the first of them in, and a finger exploring the
/// message would find a file as big as all of it.
class Parts extends StatelessWidget {
  const Parts({super.key, required this.child});
  final Widget child;

  @override
  Widget build(BuildContext context) => Semantics(explicitChildNodes: true, child: child);
}

/// [child], whose menu ([open]) comes up by holding it, with the menu as a
/// named action too: VoiceOver has no way to hold.
class HeldMenu extends StatelessWidget {
  const HeldMenu({super.key, required this.open, required this.child, this.name});
  final VoidCallback? open;

  /// What holding it does, where that's one thing and no menu.
  final String? name;
  final Widget child;

  @override
  Widget build(BuildContext context) => Semantics(
        customSemanticsActions: open == null ? null : {CustomSemanticsAction(label: name ?? Pure.spoken('menu')): open!},
        child: child,
      );
}

/// Puts a screen reader's cursor where [node] is, before what it's on goes
/// away: it would start again from the top of the screen.
void readerTo(FocusNode node) {
  final context = node.context;
  if (context == null || !MediaQuery.accessibleNavigationOf(context)) return;
  context.findRenderObject()?.sendSemanticsEvent(const FocusSemanticEvent());
}

/// Makes [MediaQueryData.accessibleNavigation] mean what we take it for:
/// that someone gets about by a screen reader, so no channel is dragged and
/// no story moves on by itself. On Android Flutter turns it on for anything
/// that reads the tree, a password manager's service too, and those would
/// change the app for someone who sees it; so there it takes touches that
/// explore as well (ScreenReader.kt), as TalkBack's do.
class ReaderOn extends StatefulWidget {
  const ReaderOn({super.key, required this.child});
  final Widget child;

  @override
  State<ReaderOn> createState() => _ReaderOnState();
}

class _ReaderOnState extends State<ReaderOn> {
  static const _channel = MethodChannel('signal_guilds/reader');
  bool _explores = false;

  @override
  void initState() {
    super.initState();
    if (defaultTargetPlatform == TargetPlatform.android) _ask();
  }

  Future<void> _ask() async {
    void on(Object? explores) {
      if (mounted) setState(() => _explores = explores == true);
    }

    _channel.setMethodCallHandler((c) async {
      if (c.method == 'on') on(c.arguments);
    });
    try {
      on(await _channel.invokeMethod<bool>('now'));
    } on MissingPluginException {
      // Tests.
    }
  }

  @override
  Widget build(BuildContext context) {
    if (defaultTargetPlatform != TargetPlatform.android) return widget.child;
    final data = MediaQuery.of(context);
    return MediaQuery(
      data: data.copyWith(accessibleNavigation: data.accessibleNavigation && _explores),
      child: SaidAloud(on: _explores, child: widget.child),
    );
  }
}

/// On Android a live region is silent: Flutter tells the phone that it
/// changed, but never that it's live, and TalkBack passes over it. So a
/// message coming in, a notice or a send that failed wouldn't be said. This
/// looks out for live regions that are new or say something else, and has
/// them announced; on iOS Flutter does that itself.
class SaidAloud extends StatefulWidget {
  const SaidAloud({super.key, required this.on, required this.child});
  final bool on;
  final Widget child;

  @override
  State<SaidAloud> createState() => _SaidAloudState();
}

class _SaidAloudState extends State<SaidAloud> {
  SemanticsOwner? _tree;
  Map<int, String>? _live;

  @override
  void initState() {
    super.initState();
    SemanticsBinding.instance.addSemanticsEnabledListener(_find);
    _find();
  }

  @override
  void didUpdateWidget(SaidAloud old) {
    super.didUpdateWidget(old);
    if (old.on != widget.on) _find();
  }

  @override
  void dispose() {
    SemanticsBinding.instance.removeSemanticsEnabledListener(_find);
    _tree?.removeListener(_look);
    super.dispose();
  }

  /// The tree is there from the frame after semantics are turned on, and
  /// another one each time they are.
  void _find() => WidgetsBinding.instance.addPostFrameCallback((_) {
        if (!mounted) return;
        final tree = widget.on ? context.findRenderObject()?.owner?.semanticsOwner : null;
        if (tree == _tree) return;
        _tree?.removeListener(_look);
        _live = null;
        _tree = tree?..addListener(_look);
        if (tree != null) _look();
      });

  void _look() {
    final root = _tree?.rootSemanticsNode;
    if (root == null) return;
    final live = <int, String>{};
    void visit(SemanticsNode n) {
      if (n.getSemanticsData().flagsCollection.isLiveRegion) live[n.id] = _wordsOf(n);
      if (!n.mergeAllDescendantsIntoThisNode) _children(n).forEach(visit);
    }

    visit(root);
    final before = _live;
    _live = live;
    // What was on screen as the reader came on is read by moving to it.
    if (before == null) return;
    final now = [
      for (final MapEntry(:key, :value) in live.entries)
        if (before[key] != value && value.isNotEmpty) value
    ];
    if (now.isEmpty) return;
    SemanticsService.sendAnnouncement(View.of(context), now.join('\n'), Directionality.of(context));
  }

  static List<SemanticsNode> _children(SemanticsNode n) => n.debugListChildrenInOrder(DebugSemanticsDumpOrder.traversalOrder);

  static String _wordsOf(SemanticsNode n) {
    final own = n.getSemanticsData().label;
    return own.isNotEmpty ? own : [for (final c in _children(n)) _wordsOf(c)].where((w) => w.isNotEmpty).join('\n');
  }

  @override
  Widget build(BuildContext context) => widget.child;
}

/// Whether a message's spoilers have been asked for by a screen reader,
/// for its text (rich.dart) and its words alike.
class SpoilersShown extends InheritedWidget {
  const SpoilersShown({super.key, required this.shown, required super.child});
  final bool shown;

  static bool of(BuildContext context) => context.dependOnInheritedWidgetOfExactType<SpoilersShown>()?.shown ?? false;

  @override
  bool updateShouldNotify(SpoilersShown old) => shown != old.shown;
}

/// A message as one stop: "Ada, 8:55 PM, are you coming?, 2 reactions".
/// Its files, poll and buttons are stops after it; all else that can be
/// done with it is in its [actions].
class MessageStop extends StatefulWidget {
  const MessageStop({super.key, required this.msg, required this.onMenu, required this.actions, required this.child});
  final Json msg;
  final VoidCallback? onMenu;
  final Map<String, VoidCallback> actions;
  final Widget child;

  @override
  State<MessageStop> createState() => _MessageStopState();
}

class _MessageStopState extends State<MessageStop> {
  bool _shown = false;

  @override
  Widget build(BuildContext context) {
    final spoken = widget.msg['spoken'];
    final hidden = spoken is Map && spoken['shown'] != null && !_shown;
    return Said(
      Pure.spokenMessage(widget.msg, shown: _shown),
      // "Button" after every message is noise; the hint says what a tap does.
      button: false,
      parts: true,
      live: JustCame.of(context),
      onMenu: widget.onMenu,
      menuIsTap: true,
      actions: {
        if (hidden) Pure.spoken('show_spoilers'): () => setState(() => _shown = true),
        ...widget.actions,
      },
      child: SpoilersShown(shown: _shown, child: widget.child),
    );
  }
}

/// This message has only just come, to be said where the reader is (see
/// [News]).
class JustCame extends InheritedWidget {
  const JustCame({super.key, required this.now, required super.child});
  final bool now;

  static bool of(BuildContext context) => context.dependOnInheritedWidgetOfExactType<JustCame>()?.now ?? false;

  @override
  bool updateShouldNotify(JustCame old) => now != old.now;
}

/// Which messages in the open chat have just come (guild_core::spoken::news):
/// not what was there when it opened, older ones paged in, or our own.
class News {
  /// How long one counts as new. Its words are said when its row is first
  /// drawn; after this, scrolling back to it doesn't say it again.
  static const fresh = Duration(seconds: 4);

  /// The time (a test's own).
  static DateTime Function() clock = DateTime.now;

  String? _chat;
  String? _newest;
  final _came = <String, DateTime>{};

  static String _key(Json m) => '${m['author']}:${m['sent_at']}';

  /// [messages], oldest first, as [chat] shows them now.
  void look(String? chat, List<Json> messages, {DateTime? now}) {
    final at = now ?? clock();
    _came.removeWhere((_, t) => at.difference(t) >= fresh);
    final newest = messages.isEmpty ? null : _key(messages.last);
    final (same, before) = (chat == _chat, _newest);
    _chat = chat;
    _newest = newest;
    if (!same) _came.clear();
    if (!same || before == null || newest == before) return;
    final shown = [for (final m in messages.reversed) (key: _key(m), ours: m['is_me'] == true || m['deleted'] == true)];
    for (final k in Pure.spokenNews(before, shown)) {
      _came[k] = at;
    }
  }

  bool has(Json m, {DateTime? now}) {
    final t = _came[_key(m)];
    return t != null && (now ?? clock()).difference(t) < fresh;
  }
}
