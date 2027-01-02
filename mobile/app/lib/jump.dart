// Discord's ways through a chat's history, as on the desktop (its
// app/unread.rs): the red "NEW" line above the first message that was
// unread when the chat was opened, which the chat opens at; the bar over
// the messages ("4 new messages since 22:15", Mark as read); Jump to
// present when scrolled up or when newer messages come in below; and a
// reply's quote taking you to its original, flashed.
//
// guild-core finds the first unread message (`unread_marker`) and how far
// back a message is (`message_depth`). Lists build their rows lazily, so a
// message far away has no widget to scroll to yet: [ChatJumps] steps
// toward it by about what lies between, then lines it up exactly.

import 'dart:async';
import 'dart:math' as math;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/scheduler.dart';

import 'cards.dart';
import 'held_rows.dart';
import 'notice_lift.dart';
import 'pure.dart';
import 'skin.dart';
import 'store.dart' show Json;
import 'theme.dart';

/// A message's key: who sent it, and when.
String messageKey(Json m) => '${m['author']}:${m['sent_at']}';

/// The row [key]'s message shows in, among [messages]: its own, or the one
/// whose card it's the video of (card_video.dart). Null if it's in none.
String? rowOf(String key, Iterable<Json> messages) {
  for (final m in messages) {
    final video = m['card_video'];
    if (messageKey(m) == key || (video is Map && messageKey(video.cast<String, dynamic>()) == key)) return messageKey(m);
  }
  return null;
}

/// Where a chat was read to: the message whose row was at the top of the
/// view, and how far below the top of the view its bottom edge was.
typedef ChatSpot = ({String key, double below});

/// Where each chat was left, for as long as the app runs, so going back
/// to one opens where you were (as on the desktop). A chat left at its
/// newest message isn't kept: it opens there anyway.
class ScrollSpots {
  final _at = <String, ChatSpot>{};

  /// [chat] was left at [spot] (null: at the newest message).
  void leave(String? chat, ChatSpot? spot) {
    if (chat == null) return;
    if (spot == null) {
      _at.remove(chat);
    } else {
      _at[chat] = spot;
    }
  }

  ChatSpot? of(String? chat) => chat == null ? null : _at[chat];

  /// The open chat's list, for where it's read to now.
  ChatJumps? _open;

  /// What's read in the open chat now.
  Reading get reading => (key: _open?.spot?.key, newest: _open?.atNewest ?? false);
}

/// The message read in a chat while scrolled up, by its key; null at the
/// [newest], or while nothing says.
typedef Reading = ({String? key, bool newest});

/// A list that's let go of its chat's newest messages (held_messages.dart):
/// when the newest was sent, how many came from others since they were let
/// go, and how to have them again.
typedef MoreBelow = ({int newestAt, int came, Future<void> Function() toNewest});

/// We acted in the chat since its [marker] was taken (sent, reacted, voted
/// or edited, here or on another device): it's read, so the NEW line and
/// the bar go, as Discord's do. [acted] is `acted_in` from guild-core, which
/// the marker's `acted` was as it was taken (engine/acted.rs in core).
bool actedSince(Json? marker, Object? acted) => marker != null && acted is int && acted > ((marker['acted'] as int?) ?? 0);

/// Where a list is and where it can go: rows it has built, the message
/// flashing after a jump, a jump's note, and what came in below while
/// scrolled up. One per chat screen; [JumpList] draws with it.
///
/// It also keeps your place. In a list that grows up, scroll offsets count
/// from the bottom, so anything that changes below what you're reading
/// pushes it up: a new message, an image or link preview loading,
/// reactions, the typing line taking room under the list. Worse, Flutter's
/// lists keep offsets where their index was, and the newest message is
/// index 0. So more than [keepPlaceFrom] from the newest, the list's
/// scroll position ([_Keeper]) holds on every layout to the row edge
/// nearest the top of the view, whatever moved, before the frame is
/// painted. A drag or fling moves freely: the edge is taken again after
/// each layout. At the newest end, new messages show at the bottom as
/// before.
///
/// A message the list was sent to (the NEW line, a jump) is held at its
/// place anywhere, near the newest too, until something else moves the list
/// ([_Aim]).
///
/// The rows themselves go with their messages, by key ([_drew]), whatever
/// comes in, goes, or loads above: reused by position, every row became
/// another message's at each new one, so all the pictures loaded again,
/// and a spoiler opened in one message was open in the next.
class ChatJumps extends ChangeNotifier implements RowsHolder {
  ChatJumps({this.reverse = true}) {
    controller.addListener(_scrolled);
  }

  /// Newest at the bottom with the list growing up (a channel), or oldest
  /// first from the top (a thread).
  final bool reverse;
  late final ScrollController controller = _KeepingController(this);

  /// How long a jumped-to message stays highlighted, and a note shows.
  static const flashFor = Duration(milliseconds: 2500);
  static const noteFor = Duration(seconds: 3);

  /// Within this of the newest message counts as there (Pure.presentAtNewest).
  static double get nearNewest => Pure.presentAtNewest;

  /// Further than this from the newest, the view stays put as messages
  /// come in; nearer, they show at the bottom.
  static const keepPlaceFrom = 48.0;

  final _rows = <String, _RowState>{};
  List<Json> _messages = const [];
  _Aim? _aim;

  /// The messages' rows, by place, and their places by row ([_drew]).
  List<String> _names = const [];
  Map<String, int> _places = const {};
  String? _flashing;
  String? _note;
  Timer? _flashTimer;
  Timer? _noteTimer;
  int _newBelow = 0;
  bool _far = false;

  /// The list's end isn't the chat's.
  MoreBelow? _more;
  bool _disposed = false;

  String? get flashing => _flashing;
  String? get note => _note;

  /// Where the reader is as of the last layout (the row edge [_Keeper]
  /// holds to); null at the newest end. Kept in [ScrollSpots] when the
  /// chat is left.
  ChatSpot? get spot => _spot;
  ChatSpot? _spot;

  /// Messages from others that came in below while scrolled up.
  int get newBelow => _newBelow;

  /// What Jump to present says, or null when it isn't shown: scrolled up
  /// more than a screen, or newer messages came in below.
  String? get presentLabel {
    if (!controller.hasClients) return null;
    final view = controller.position.viewportDimension;
    // Core's rule and words, the desktop's too. With more messages below
    // than are here, it's more than a screen.
    return Pure.presentLabel(_more == null ? _fromNewest : view * 2, view, _newBelow);
  }

  @override
  void dispose() {
    _disposed = true;
    _flashTimer?.cancel();
    _noteTimer?.cancel();
    controller.dispose();
    super.dispose();
  }

  void _changed() {
    if (!_disposed) notifyListeners();
  }

  double get _fromNewest {
    final p = controller.position;
    return reverse ? p.pixels - p.minScrollExtent : p.maxScrollExtent - p.pixels;
  }

  /// The newest message is in view, as near as counts.
  bool get atNewest => _more == null && controller.hasClients && controller.position.hasContentDimensions && _fromNewest < nearNewest;

  void _scrolled() {
    if (!controller.hasClients) return;
    final p = controller.position;
    final far = _fromNewest > p.viewportDimension;
    var changed = far != _far;
    _far = far;
    if (_more == null && _fromNewest < nearNewest && _newBelow > 0) {
      _newBelow = 0;
      changed = true;
    }
    // Told of getting there, too, for a chat that's read there.
    final at = atNewest;
    changed |= at && !_at;
    _at = at;
    if (changed) _changed();
  }

  bool _at = false;

  /// The list was drawn with [messages] (oldest first). Each names its row
  /// by its key; should two have the same one, the second's is told apart,
  /// or the list would give both the one row.
  void _drew(List<Json> messages) {
    if (identical(messages, _messages) && messages.length == _names.length) return;
    _messages = messages;
    _names = [];
    _places = {};
    for (final m in messages) {
      var name = messageKey(m);
      while (_places.containsKey(name)) {
        name = '$name+';
      }
      _places[name] = _names.length;
      _names.add(name);
    }
  }

  /// The rows with a place in the list: one only kept (a voice message
  /// that plays) isn't.
  Iterable<_RowState> get _laidOut => _rows.values.where((r) => _edgeOf(r) != null);

  /// The messages changed (oldest first). Ours, new at the bottom, take
  /// us down to them. Away from the newest the view stays put, and what
  /// came in from others is counted for Jump to present: by core while the
  /// newest aren't here.
  void _listChanged(JumpList was, JumpList now) {
    if (was.messages.isEmpty || now.messages.isEmpty || !controller.hasClients) return;
    int at(Json m) => m['sent_at'] as int;
    final last = was.moreBelow?.newestAt ?? at(was.messages.last);
    final more = now.moreBelow;
    // At the newest, what comes in is followed, from the NEW line too.
    if (atNewest && at(now.messages.last) > last) _aim = null;
    if (more == null && at(now.messages.last) > last && now.messages.last['is_me'] == true) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (!_disposed) toNewest();
      });
      return;
    }
    if (more == null && was.moreBelow == null && _fromNewest < nearNewest) return;
    final n = more == null
        ? now.messages.reversed.takeWhile((m) => at(m) > last).where((m) => m['is_me'] != true).length
        : more.came - (was.moreBelow?.came ?? 0);
    if (n > 0) {
      _newBelow += n;
      _changed();
    }
  }

  /// The edges the list holds to while away from the newest: rows' bottom
  /// edges as scroll offsets, the one nearest below the top of the view
  /// first (so what's above it stays, and what's below grows down). The
  /// others stand in when a burst of messages moves that row out of what
  /// the list lays out. They're read from the rows' slots, not measured, so
  /// this works during layout.
  List<_Edge> _edgesNearTop(ScrollPosition p) {
    final top = p.pixels + p.viewportDimension;
    final edges = [
      for (final MapEntry(:key, value: row) in _rows.entries)
        if (_edgeOf(row) case final edge?) (key: key, index: row.widget.index, edge: edge)
    ];
    // At or below the top edge first, nearest first; then those above it.
    double score(double edge) => top - edge >= 0 ? top - edge : 1e9 + edge - top;
    edges.sort((a, b) => score(a.edge).compareTo(score(b.edge)));
    return edges;
  }

  @override
  bool get holds => controller.hasClients && (controller.position as _Keeper).holds;

  @override
  bool get sent => reverse && controller.hasClients && (controller.position as _Keeper).sent;

  /// A row's bottom edge as a scroll offset, if the list laid it out.
  static double? _edgeOf(_RowState? row) {
    final slot = row?._slot;
    final data = slot?.parentData;
    final sliver = slot?.parent;
    if (data is! SliverMultiBoxAdaptorParentData || data.keptAlive || sliver is! RenderSliver) return null;
    final at = data.layoutOffset;
    return at == null ? null : sliver.constraints.precedingScrollExtent + at;
  }

  Future<void> _animateTo(double to) =>
      controller.animateTo(to, duration: const Duration(milliseconds: 300), curve: Curves.easeOutCubic);

  /// The list index of a message, or null if the list doesn't have it.
  int? _indexOf(String key) {
    final i = _places[key];
    if (i == null) return null;
    return reverse ? _names.length - 1 - i : i;
  }

  /// Highlight [key] for a moment.
  void flash(String key) {
    _flashing = rowOf(key, _messages) ?? key;
    _flashTimer?.cancel();
    _flashTimer = Timer(flashFor, () {
      _flashing = null;
      _changed();
    });
    _changed();
  }

  /// A small note over the messages ("Original message was deleted").
  void showNote(String text) {
    _note = text;
    _noteTimer?.cancel();
    _noteTimer = Timer(noteFor, () {
      _note = null;
      _changed();
    });
    _changed();
  }

  /// To the newest message.
  Future<void> toNewest({bool animate = true}) async {
    _newBelow = 0;
    _aim = null;
    _changed();
    if (_more case final more?) {
      await more.toNewest();
      // The list draws them on its next frames.
      for (var i = 0; i < 20 && _more != null && !_disposed; i++) {
        await _frame();
      }
      animate = false;
      if (_disposed) return;
    }
    if (!controller.hasClients) return;
    final p = controller.position;
    final to = reverse ? p.minScrollExtent : p.maxScrollExtent;
    if (animate && (p.pixels - to).abs() < p.viewportDimension * 4) {
      await _animateTo(to);
      // Messages that came in on the way: on down to them, unless the
      // reader stopped us.
      if (_disposed || !controller.hasClients) return;
      final q = controller.position;
      final end = reverse ? q.minScrollExtent : q.maxScrollExtent;
      if (q.pixels == to && to != end && !q.isScrollingNotifier.value) controller.jumpTo(end);
    } else {
      controller.jumpTo(to);
    }
  }

  /// Scroll [key]'s row into view: its top a little under the top of the
  /// list ([top]), or the middle. False if the list doesn't have it.
  Future<bool> reveal(String key, {bool top = false, bool animate = true}) async {
    key = rowOf(key, _messages) ?? key;
    for (var step = 0; step < 60 && !_disposed; step++) {
      if (!controller.hasClients) return false;
      final p = controller.position;
      final to = _revealAt(key, top);
      if (to != null) {
        if (animate && (to - p.pixels).abs() < p.viewportDimension * 3) {
          await _animateTo(to);
          // Messages that came in on the way moved it: put it right, unless
          // the reader stopped us.
          final again = _disposed || !controller.hasClients ? null : _revealAt(key, top);
          final q = _disposed || !controller.hasClients ? null : controller.position;
          if (again != null && q != null && q.pixels == to && (again - to).abs() > 0.5 && !q.isScrollingNotifier.value) {
            controller.jumpTo(again);
          }
        } else {
          controller.jumpTo(to);
        }
        _hold(key, top);
        return true;
      }
      // Not built yet: go about as far as the rows between us and it.
      final index = _indexOf(key);
      final built = [for (final r in _laidOut) r.widget.index];
      if (index == null || built.isEmpty) return false;
      final lo = built.reduce(math.min), hi = built.reduce(math.max);
      final further = index > hi;
      final rows = further ? index - hi : lo - index;
      final by = math.max(p.viewportDimension * 0.5, rows * _rowHeight());
      final next = (p.pixels + (further ? by : -by)).clamp(p.minScrollExtent, p.maxScrollExtent);
      if (next == p.pixels) return false;
      controller.jumpTo(next);
      await _frame();
    }
    return false;
  }

  /// The list is at [key]'s row, where [_revealAt] has it: hold it there.
  void _hold(String key, bool top) {
    if (_disposed || !reverse || !controller.hasClients) return;
    final p = controller.position;
    final edge = farEdgeOf(_rows[key]?._slot), to = _revealAt(key, top, clamp: false);
    // Not there: the reader stopped it on its way.
    if (edge == null || to == null || (to.clamp(p.minScrollExtent, p.maxScrollExtent) - p.pixels).abs() > 1) return;
    _aim = (key: key, below: to + p.viewportDimension - edge, at: p.pixels);
  }

  /// The reader is writing: at the newest message, that's what stays in
  /// view as the keyboard takes room.
  void letGo() => _aim = null;

  /// Where the list goes to show [key]'s row: its top a little under the
  /// top of the list ([top]), or the middle. Null while it isn't built.
  /// [clamp]: as far as the list goes.
  double? _revealAt(String key, bool top, {bool clamp = true}) {
    final row = _rows[key];
    final box = _edgeOf(row) == null ? null : row?.context.findRenderObject();
    if (box is! RenderBox || !box.attached || !box.hasSize) return null;
    final p = controller.position;
    final viewport = RenderAbstractViewport.of(box);
    // In a list that grows up, 1.0 is the top; in one that grows down, 0.
    final align = top ? (reverse ? 1.0 : 0.0) : 0.5;
    var to = viewport.getOffsetToReveal(box, align).offset;
    // A little of what's above it shows too.
    if (top) to += reverse ? 8 : -8;
    return clamp ? to.clamp(p.minScrollExtent, p.maxScrollExtent) : to;
  }

  /// The built rows' average height, to guess how far unbuilt ones are.
  double _rowHeight() {
    var sum = 0.0, n = 0;
    for (final r in _laidOut) {
      final b = r.context.findRenderObject();
      if (b is RenderBox && b.hasSize) {
        sum += b.size.height;
        n++;
      }
    }
    return n == 0 ? 60 : sum / n;
  }

  /// A reply's quote was tapped: go to its original and flash it.
  /// [reachBack] shows more of the chat when it's further back than what's
  /// shown (true once it is); without it everything is already here, as
  /// in a thread.
  Future<void> toOriginal(Json quote, {ReachBack? reachBack}) async {
    final author = quote['author'] as String?;
    final at = quote['sent_at'] as int?;
    if (author == null || at == null) return;
    var key = '$author:$at';
    final here = await _held(key, reachBack);
    if (_disposed) return;
    key = rowOf(key, _messages) ?? key;
    if (!here || _messages.any((m) => messageKey(m) == key && m['deleted'] == true)) {
      showNote(Pure.chat('message', 'original_deleted'));
      return;
    }
    if (await reveal(key)) flash(key);
  }

  /// The row of the NEW line went out of view above: jump back to it.
  Future<void> toNewLine(String key, {ReachBack? reachBack}) async {
    if (await _held(key, reachBack)) await reveal(key, top: true);
  }

  /// Whether the list has [key]'s message, once [reachBack] has had it
  /// shown if it wasn't.
  Future<bool> _held(String key, ReachBack? reachBack) async {
    bool here() => rowOf(key, _messages) != null;
    final colon = key.lastIndexOf(':');
    final sentAt = int.tryParse(key.substring(colon + 1));
    if (!here() && reachBack != null && colon > 0 && sentAt != null && await reachBack(key.substring(0, colon), sentAt)) {
      // The list draws the longer history on its next frames.
      for (var i = 0; i < 20 && !here() && !_disposed; i++) {
        await _frame();
      }
    }
    return !_disposed && here();
  }

  /// Back to where a chat was left ([ScrollSpots]): the same row at the
  /// top, its bottom edge as far below the top of the view as it was.
  /// [reachBack] shows more of the chat when that row is further back than
  /// what's shown now. False if it isn't there any more.
  Future<bool> restore(ChatSpot spot, {ReachBack? reachBack}) async {
    if (!await _held(spot.key, reachBack) || !await reveal(spot.key, top: true, animate: false)) return false;
    _aim = null;
    // Built and laid out now: line its edge up exactly.
    await _frame();
    final edge = _disposed || !controller.hasClients ? null : _edgeOf(_rows[spot.key]);
    if (edge == null) return true;
    final p = controller.position;
    controller.jumpTo((edge + spot.below - p.viewportDimension).clamp(p.minScrollExtent, p.maxScrollExtent));
    return true;
  }

  static Future<void> _frame() {
    SchedulerBinding.instance.scheduleFrame();
    return SchedulerBinding.instance.endOfFrame;
  }
}

/// Shows more of a chat, to have one's message in its list. True once it is.
typedef ReachBack = Future<bool> Function(String author, int sentAt);

/// A row's message, place in the list and bottom edge, as laid out.
typedef _Edge = ({String key, int index, double edge});

/// The message a list was sent to: how far [below] the top of the view its
/// row's top goes (as far as the list goes, for one near its end), and
/// where the list was as it was last put there. Anywhere else, something
/// has scrolled it since. The desktop's app/hold.rs.
typedef _Aim = ({String key, double below, double at});

/// Makes the list's scroll position a [_Keeper].
class _KeepingController extends ScrollController {
  _KeepingController(this.jumps);
  final ChatJumps jumps;

  @override
  ScrollPosition createScrollPosition(ScrollPhysics physics, ScrollContext context, ScrollPosition? oldPosition) => _Keeper(
        jumps,
        physics: physics,
        context: context,
        initialPixels: initialScrollOffset,
        keepScrollOffset: keepScrollOffset,
        oldPosition: oldPosition,
        debugLabel: debugLabel,
      );
}

/// A list's scroll position that keeps the reader's place (see
/// [ChatJumps]). After each layout it notes the row edge nearest the top
/// of the view and the view's height. On the next layout, if that edge
/// moved or the view changed height, it moves pixels by as much, on top of
/// whatever scrolling happened meanwhile, so a drag or fling still goes
/// where it's taken.
class _Keeper extends ScrollPositionWithSingleContext {
  _Keeper(
    this.jumps, {
    required super.physics,
    required super.context,
    super.initialPixels,
    super.keepScrollOffset,
    super.oldPosition,
    super.debugLabel,
  });

  final ChatJumps jumps;

  /// The edges held to (the first that's still laid out counts), and the
  /// view's height then. Null at the newest end, where nothing is held.
  ({List<_Edge> edges, double view})? _place;

  /// Our own jumps animate to where they're going; the place is taken
  /// again when they end.
  bool get holds => _place != null && activity is! DrivenScrollActivity;

  /// On one of our jumps, or at the beginning by one.
  bool get sent => jumps._more == null && (activity is DrivenScrollActivity || (activity is IdleScrollActivity && hasContentDimensions && pixels <= minScrollExtent));

  @override
  void correctBy(double correction) {
    super.correctBy(correction);
    // The list moved its rows and pixels together (as when more came in
    // before them, held_rows.dart, or it finds the newest row isn't where it
    // guessed): the edges moved with them.
    final p = _place;
    if (p != null) {
      _place = (edges: [for (final e in p.edges) (key: e.key, index: e.index, edge: e.edge + correction)], view: p.view);
    }
    if (jumps._aim case final a?) jumps._aim = (key: a.key, below: a.below, at: a.at + correction);
  }

  /// Where the list has its [_Aim] in place, as far as it goes. Null
  /// without one: an aim that's over is let go.
  double? _toAim(double minScrollExtent, double maxScrollExtent) {
    final aim = jumps._aim;
    if (aim == null) return null;
    if (pixels != aim.at) {
      jumps._aim = null;
      return null;
    }
    final edge = farEdgeOf(jumps._rows[aim.key]?._slot);
    return edge == null ? null : (edge + aim.below - viewportDimension).clamp(minScrollExtent, maxScrollExtent);
  }

  @override
  bool applyContentDimensions(double minScrollExtent, double maxScrollExtent) {
    final to = _toAim(minScrollExtent, maxScrollExtent);
    if (to != null && (to - pixels).abs() > 0.01) {
      correctBy(to - pixels);
      return false;
    }
    final p = _place;
    if (to == null && p != null && holds) {
      for (final was in p.edges) {
        final edge = ChatJumps._edgeOf(jumps._rows[was.key]);
        if (edge == null) continue;
        // The edge's distance from the top of the view is
        // pixels + view - edge: keep it.
        final by = (edge - was.edge) - (viewportDimension - p.view);
        final to = (pixels + by).clamp(minScrollExtent, maxScrollExtent);
        if ((to - pixels).abs() > 0.01) {
          // Through correctBy, so the next pass also restarts a fling from
          // here. Held to as it is then: the list may still correct itself.
          correctBy(to - pixels);
          _place = (
            edges: [
              for (final e in p.edges)
                if (ChatJumps._edgeOf(jumps._rows[e.key]) case final edge?) (key: e.key, index: e.index, edge: edge)
            ],
            view: viewportDimension,
          );
          return false;
        }
        break;
      }
    }
    if (!super.applyContentDimensions(minScrollExtent, maxScrollExtent)) return false;
    final away = jumps.reverse && (jumps._more != null || pixels - minScrollExtent > ChatJumps.keepPlaceFrom);
    final edges = away ? jumps._edgesNearTop(this) : const <_Edge>[];
    _place = edges.isEmpty ? null : (edges: edges, view: viewportDimension);
    // The same edge is where the chat was read to, if it's left now.
    jumps._spot = edges.isEmpty ? null : (key: edges.first.key, below: pixels + viewportDimension - edges.first.edge);
    return true;
  }
}

/// A chat's messages with the NEW line, the unread bar, Jump to present,
/// jumps to a message and their flash. [row] builds a message's row (its
/// tile); the list adds the rest.
class JumpList extends StatefulWidget {
  const JumpList({
    super.key,
    required this.jumps,
    required this.messages,
    required this.row,
    this.end,
    this.newKey,
    this.visit,
    this.jumpTo,
    this.unread,
    this.onMarkRead,
    this.present = true,
    this.padding = EdgeInsets.zero,
    this.place,
    this.spots,
    this.reachBack,
    this.moreBelow,
    this.back,
    this.onNewest,
  });

  final ChatJumps jumps;

  /// Changes when the app is back in front and something new came in the
  /// open chat: at the newest, it goes to the new NEW line.
  final Object? back;

  /// Wanted while the chat waits for its newest message to be read
  /// (GuildStore.readWaits): called once that's in view, after layout.
  /// `scrolled`: the reader went there, it didn't open there.
  final void Function(bool scrolled)? onNewest;

  /// Oldest first.
  final List<Json> messages;
  final Widget Function(BuildContext context, int index) row;

  /// Past the last message in list order: a channel's intro at the top of
  /// a list that grows up, or a thread's "no replies yet" under it.
  final Widget? end;

  /// The NEW line goes above this message.
  final String? newKey;

  /// Changes each time a chat is opened: it opens at the NEW line, or else
  /// at the newest message.
  final Object? visit;

  /// A message to open at instead, flashed (a mention picked in the
  /// inbox). Read with [visit]; when the list doesn't have it, the chat
  /// opens as it would without.
  final String? jumpTo;

  /// The bar's marker ({count, more, sent_at}); null: no bar.
  final Json? unread;
  final VoidCallback? onMarkRead;

  /// Offer Jump to present.
  final bool present;
  final EdgeInsets padding;

  /// Which chat this is, and where chats were left: leaving it keeps its
  /// place in [spots], and it opens there again unless something else
  /// says where (a message jumped to, the NEW line).
  final String? place;
  final ScrollSpots? spots;

  /// Shows more of the chat, for a place further back than what's shown.
  final ReachBack? reachBack;

  /// The chat has newer messages than are here; null: these are the newest.
  final MoreBelow? moreBelow;

  @override
  State<JumpList> createState() => _JumpListState();
}

class _JumpListState extends State<JumpList> with WidgetsBindingObserver {
  ChatJumps get jumps => widget.jumps;

  /// This chat's next open may go back to where it was left (not a jump
  /// within the chat already open, whose visit changes too).
  bool _arrived = true;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    jumps.addListener(_redraw);
    widget.spots?._open = jumps;
    _open();
  }

  /// How much of the window the keyboard has.
  double _keyboard = 0;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _keyboard = View.of(context).viewInsets.bottom;
  }

  @override
  void didChangeMetrics() {
    if (!mounted) return;
    final now = View.of(context).viewInsets.bottom;
    if (now > _keyboard) jumps.letGo();
    _keyboard = now;
  }

  @override
  void didUpdateWidget(JumpList old) {
    super.didUpdateWidget(old);
    if (old.jumps != widget.jumps) {
      old.jumps.removeListener(_redraw);
      widget.jumps.addListener(_redraw);
      widget.spots?._open = jumps;
    }
    // Another chat in the same list: keep where this one was read to (the
    // last layout's, so it's the chat being left).
    if (old.place != widget.place) {
      old.spots?.leave(old.place, old.jumps.spot);
      _arrived = true;
    }
    if (old.visit != widget.visit) {
      _open();
    } else if (old.back != widget.back && widget.newKey != null && jumps.atNewest) {
      _toLine(widget.newKey!);
    } else if (!identical(old.messages, widget.messages)) {
      jumps._listChanged(old, widget);
    }
  }

  @override
  void dispose() {
    widget.spots?.leave(widget.place, jumps.spot);
    if (widget.spots?._open == jumps) widget.spots?._open = null;
    WidgetsBinding.instance.removeObserver(this);
    jumps.removeListener(_redraw);
    super.dispose();
  }

  void _redraw() {
    if (!mounted) return;
    setState(() {});
    if (jumps.atNewest) _seen(true);
  }

  /// A chat was opened: to the message jumped to, its NEW line, where it
  /// was left, or else the newest message.
  void _open() {
    if (widget.visit == null) return;
    final key = widget.newKey;
    final target = widget.jumpTo;
    final spot = _arrived ? widget.spots?.of(widget.place) : null;
    _arrived = false;
    final reachBack = widget.reachBack;
    _place(() async {
      if (target != null && await jumps.reveal(target, animate: false)) {
        jumps.flash(target);
        return;
      }
      if (!mounted) return;
      if (key != null && await jumps.reveal(key, top: true, animate: false)) return;
      if (!mounted) return;
      if (spot != null && await jumps.restore(spot, reachBack: reachBack)) return;
      if (mounted) await jumps.toNewest(animate: false);
    });
  }

  void _toLine(String key) => _place(() async => await jumps.reveal(key, top: true, animate: false));

  /// Puts the list where a chat opens, once it's laid out. Until it's
  /// there, where it happens to be isn't where the reader is.
  int _placing = 0;
  bool _placed = false;
  void _place(Future<void> Function() go) {
    final n = ++_placing;
    _placed = false;
    WidgetsBinding.instance.addPostFrameCallback((_) async {
      if (!mounted) return;
      jumps._newBelow = 0;
      await go();
      if (!mounted || n != _placing) return;
      _placed = true;
      _seen(false);
    });
  }

  /// Whether [JumpList.onNewest] has been told since the list last changed.
  bool _asked = false;

  /// After the next layout: is the newest message in view?
  void _seen(bool scrolled) {
    if (widget.onNewest == null || _asked) return;
    _asked = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _asked = false;
      if (mounted && _placed && jumps.atNewest) widget.onNewest?.call(scrolled);
    });
    WidgetsBinding.instance.scheduleFrame();
  }

  static const _end = ValueKey('list-end');

  /// Where a row is now, for the list to find it again when messages came
  /// in, went, or older ones loaded.
  int? _placeOf(Key key) {
    if (key == _end) return widget.end == null ? null : widget.messages.length;
    return key is ValueKey<String> ? jumps._indexOf(key.value) : null;
  }

  @override
  Widget build(BuildContext context) {
    final msgs = widget.messages;
    jumps._drew(msgs);
    jumps._more = widget.moreBelow;
    if (_placed) _seen(false);
    final n = msgs.length;
    final unread = widget.unread;
    final newKey = widget.newKey;
    final label = widget.present ? jumps.presentLabel : null;
    final note = jumps.note;
    final on = Palette.on(context);
    final flash = on.wash(Palette.accent, 0x33);
    return CustomMultiChildLayout(delegate: _BarAndRows(), children: [
      if (unread != null)
        LayoutId(
          id: _Part.bar,
          child: SingleChildScrollView(
            primary: false,
            physics: const NeverScrollableScrollPhysics(),
            child: UnreadBar(
              text: Pure.unreadBar(unread['count'] as int? ?? 0, unread['more'] == true, unread['sent_at'] as int? ?? 0),
              onTap: newKey == null ? null : () => jumps.toNewLine(newKey, reachBack: widget.reachBack),
              onMarkRead: widget.onMarkRead,
            ),
          ),
        ),
      LayoutId(
        id: _Part.rows,
        child: Stack(children: [
          HeldRows.builder(
            holder: jumps,
            controller: jumps.controller,
            reverse: jumps.reverse,
            padding: widget.padding,
            itemCount: n + (widget.end == null ? 0 : 1),
            findChildIndexCallback: _placeOf,
            itemBuilder: (context, i) {
              if (i == n) return KeyedSubtree(key: _end, child: widget.end!);
              final idx = jumps.reverse ? n - 1 - i : i;
              final key = jumps._names[idx];
              return _Row(
                key: ValueKey(key),
                jumps: jumps,
                id: key,
                index: i,
                child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
                  if (key == newKey) const NewDivider(),
                  // Always the same box, so a row's state survives its flash.
                  AnimatedContainer(
                    duration: const Duration(milliseconds: 400),
                    // A message on a card shows it there.
                    color: jumps.flashing == key && on.card == null ? flash : flash.withAlpha(0),
                    child: widget.row(context, idx),
                  ),
                ]),
              );
            },
          ),
          if (note != null) Positioned(top: 8, left: 0, right: 0, child: OnPaper(Ground.beside, child: Center(child: JumpNote(text: note)))),
          if (label != null)
            // Notices keep above it (notice_lift.dart).
            Positioned(left: 12, right: 12, bottom: 8, child: NoticeClear(child: JumpToPresentBar(label: label, onTap: () => jumps.toNewest()))),
        ]),
      ),
    ]);
  }
}

/// Tells [ChatJumps] where a message's row is while it's built.
class _Row extends StatefulWidget {
  const _Row({super.key, required this.jumps, required this.id, required this.index, required this.child});
  final ChatJumps jumps;
  final String id;
  final int index;
  final Widget child;
  @override
  State<_Row> createState() => _RowState();
}

class _RowState extends State<_Row> {
  /// The row's slot in the list: the render object the list lays out.
  RenderObject? get _slot {
    RenderObject? ro = context.findRenderObject();
    while (ro != null && ro.parent is! RenderSliverMultiBoxAdaptor) {
      ro = ro.parent;
    }
    return ro != null && ro.attached ? ro : null;
  }

  // Listed while active, so the list (even mid-layout) only meets rows
  // that are in it.
  void _list() => widget.jumps._rows[widget.id] = this;
  void _unlist(_Row w) {
    if (w.jumps._rows[w.id] == this) w.jumps._rows.remove(w.id);
  }

  @override
  void initState() {
    super.initState();
    _list();
  }

  @override
  void didUpdateWidget(_Row old) {
    super.didUpdateWidget(old);
    // Its message is the same (the key's), but the chat may have another
    // [ChatJumps].
    _unlist(old);
    _list();
  }

  @override
  void activate() {
    super.activate();
    _list();
  }

  @override
  void deactivate() {
    _unlist(widget);
    super.deactivate();
  }

  @override
  Widget build(BuildContext context) => widget.child;
}

/// Discord's red line over the first unread message, "NEW" at its end.
class NewDivider extends StatelessWidget {
  const NewDivider({super.key});

  @override
  Widget build(BuildContext context) => OwnCard(pill: true, child: Padding(
        padding: Palette.on(context).card == null ? const EdgeInsets.fromLTRB(16, 10, 12, 2) : const EdgeInsets.fromLTRB(14, 5, 8, 5),
        child: Row(children: [
          // The red that reads as text: the fill red is too faint on Ash's
          // chat for a hairline.
          Expanded(child: Container(height: 1, color: Palette.danger)),
          Container(
            padding: const EdgeInsets.symmetric(horizontal: 5, vertical: 1),
            decoration: BoxDecoration(color: Palette.dangerFill, borderRadius: BorderRadius.circular(4)),
            child: Text(Pure.chat('message', 'new'), style: const TextStyle(color: Colors.white, fontSize: 10, fontWeight: FontWeight.w800)),
          ),
        ]),
      ));
}

/// The bar over the messages: "4 new messages since 22:15", Mark as read.
/// A tap on it goes back to the NEW line. Its words are never cut: since
/// when is at their end in some languages, which is what a cut would take.
/// They go beside the button on two lines (no higher than it is, with text
/// of the usual size), or over it where that's too few.
class UnreadBar extends StatelessWidget {
  const UnreadBar({super.key, required this.text, this.onTap, this.onMarkRead});
  final String text;
  final VoidCallback? onTap;
  final VoidCallback? onMarkRead;

  static const _start = 12.0, _pad = 12.0, _icon = 18.0, _gap = 8.0;

  /// Whether the words have two lines' room in [width], less [button]'s.
  bool _beside(BuildContext context, double width, TextStyle words, String button, TextStyle on) {
    final size = MediaQuery.textScalerOf(context), base = DefaultTextStyle.of(context).style;
    TextPainter of(String text, TextStyle style, int lines) =>
        TextPainter(text: TextSpan(text: text, style: base.merge(style)), textScaler: size, textDirection: Directionality.of(context), maxLines: lines);
    final label = of(button, on, 1)..layout();
    final room = width - _start - (_pad + _icon + _gap + label.width + _pad);
    label.dispose();
    if (room <= 0) return false;
    final said = of(text, words, 2)..layout(maxWidth: room);
    final fits = !said.didExceedMaxLines && said.minIntrinsicWidth <= room;
    said.dispose();
    return fits;
  }

  @override
  Widget build(BuildContext context) => LayoutBuilder(builder: (context, box) {
        final style = TextStyle(color: Palette.onAccent, fontWeight: FontWeight.w700, fontSize: 13.5);
        const on = TextStyle(fontSize: 14, fontWeight: FontWeight.w700);
        final read = Pure.appWords['mark_read'] as String;
        final words = Text(text, style: style);
        final button = TextButton.icon(
          key: const ValueKey('unread-mark-read'),
          onPressed: onMarkRead,
          style: TextButton.styleFrom(
              foregroundColor: Palette.onAccent, visualDensity: VisualDensity.compact, padding: const EdgeInsets.symmetric(horizontal: _pad)),
          icon: const Icon(Icons.done_all_rounded, size: _icon),
          label: Text(read, style: on),
        );
        return _around(_beside(context, box.maxWidth - 16, style, read, on)
            ? Row(children: [Expanded(child: words), button])
            : Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
                Padding(padding: const EdgeInsetsDirectional.only(top: 8, end: _pad), child: words),
                Align(alignment: AlignmentDirectional.centerEnd, child: button),
              ]));
      });

  Widget _around(Widget inside) => Padding(
        padding: const EdgeInsets.fromLTRB(8, 6, 8, 0),
        child: Material(
          color: Palette.accent,
          borderRadius: BorderRadius.circular(8),
          child: Semantics(button: true, child: InkWell(
            key: const ValueKey('unread-bar'),
            borderRadius: BorderRadius.circular(8),
            onTap: onTap,
            child: Padding(padding: const EdgeInsetsDirectional.only(start: _start), child: inside),
          )),
        ),
      );
}

enum _Part { bar, rows }

/// The bar of unread messages over the rows. It's as tall as it likes, and
/// cut where that's more than there is (large text, and the keyboard and
/// the command list both up): a Column would draw it over the composer.
class _BarAndRows extends MultiChildLayoutDelegate {
  @override
  void performLayout(Size size) {
    var top = 0.0;
    if (hasChild(_Part.bar)) {
      top = layoutChild(_Part.bar, BoxConstraints(minWidth: size.width, maxWidth: size.width, maxHeight: size.height)).height;
      positionChild(_Part.bar, Offset.zero);
    }
    layoutChild(_Part.rows, BoxConstraints.tight(Size(size.width, size.height - top)));
    positionChild(_Part.rows, Offset(0, top));
  }

  @override
  bool shouldRelayout(_BarAndRows oldDelegate) => false;
}

/// Discord's bar above the composer while scrolled up: "You're viewing
/// older messages" or "3 new messages", and Jump to present.
class JumpToPresentBar extends StatelessWidget {
  const JumpToPresentBar({super.key, required this.label, required this.onTap});
  final String label;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) => Material(
        color: Palette.accent,
        elevation: 3,
        borderRadius: BorderRadius.circular(8),
        child: Semantics(button: true, child: InkWell(
          key: const ValueKey('jump-to-present'),
          borderRadius: BorderRadius.circular(8),
          onTap: onTap,
          child: Padding(
            padding: const EdgeInsets.fromLTRB(12, 9, 10, 9),
            // Side by side, or one over the other where both don't fit:
            // neither is cut.
            child: Wrap(
              alignment: WrapAlignment.spaceBetween,
              crossAxisAlignment: WrapCrossAlignment.center,
              spacing: 8,
              runSpacing: 2,
              children: [
                Text(label, style: TextStyle(color: Palette.onAccent, fontSize: 13.5)),
                Row(mainAxisSize: MainAxisSize.min, children: [
                  Flexible(
                    child: Text(Pure.appWords['jump_to_present'] as String,
                        style: TextStyle(color: Palette.onAccent, fontWeight: FontWeight.w700, fontSize: 13.5)),
                  ),
                  const SizedBox(width: 4),
                  Icon(Icons.arrow_downward_rounded, size: 18, color: Palette.onAccent),
                ]),
              ],
            ),
          ),
        )),
      );
}

/// A jump's note, floating over the messages for a moment.
class JumpNote extends StatelessWidget {
  const JumpNote({super.key, required this.text});
  final String text;

  @override
  Widget build(BuildContext context) => Container(
        padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 7),
        decoration: BoxDecoration(
          color: Palette.on(context).sidebar,
          borderRadius: BorderRadius.circular(20),
          border: Border.all(color: Palette.on(context).divider),
        ),
        child: Row(mainAxisSize: MainAxisSize.min, children: [
          Icon(Icons.speaker_notes_off_outlined, size: 15, color: Palette.muted),
          const SizedBox(width: 6),
          Flexible(child: Text(text, style: TextStyle(color: Palette.text, fontSize: 13))),
        ]),
      );
}
