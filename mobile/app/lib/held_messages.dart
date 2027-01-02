// Which of the open chat's messages the phone holds: a page of the newest,
// more as the reader goes up, and past three pages only those around what
// they read, the rest given back on the way (core's Pure.held; see
// DESIGN.md, Navigation, Keeping your place). Every message held is made
// again at each change in the chat, so a long way up it had grown slow.

import 'dart:async';

import 'jump.dart' show Reading, messageKey;
import 'pure.dart';
import 'store.dart' show Json;

/// [limit] messages, up to the one sent [before]; null: up to the newest.
typedef _Window = ({int limit, int? before});

/// How far from the newest a message is (core's count), and when it was
/// sent.
typedef Far = ({int depth, int sentAt});

/// One chat's, from when it's opened till another is. What's asked of it
/// is done one at a time: each goes by what the one before left held. Each
/// gives the messages held now, oldest first, or null once it's [left].
class HeldMessages {
  HeldMessages(this.group, this._ask);
  final String group;
  final Future<dynamic> Function(String method, Json params) _ask;

  static int get _page => Pure.limits['message_page'] as int;

  _Window _window = (limit: _page, before: null);
  List<Json> _held = const [];
  bool _left = false;

  /// Another chat was opened: nothing more is asked for this one.
  void left() => _left = true;

  /// The newest aren't held.
  bool get moreBelow => _window.before != null;

  /// When the chat's newest was sent, held or not, and how many came from
  /// others since those stopped being held.
  int newestAt = 0;
  int came = 0;

  /// Those held have reached the limit: there may be more before them.
  bool get full => _held.length >= _window.limit;

  /// As it is now, with what's come or changed. What's [reading] stays;
  /// null: the chat's just being opened.
  Future<List<Json>?> now(Reading? reading) => _turn(() => _load(reading));

  /// A page more, before the oldest.
  Future<List<Json>?> older(Reading reading) => _turn(() {
        _window = (limit: _window.limit + _page, before: _window.before);
        return _load(reading);
      });

  /// What's above the oldest one here, by core (guild_core::above): `begins`,
  /// or the `line` to show there in place of the chat's welcome, and whether
  /// something's on its way (`asking`).
  Json above = _begins;
  static const Json _begins = {'begins': true};

  /// Read up to there: core asks for a page from before it, if there may be
  /// one, and here's room for it.
  Future<void> reachedTop() => _turn(() async {
        _window = (limit: _held.length + _page, before: _window.before);
        above = await _ask('reached_top', {'group': group}) as Json? ?? _begins;
        return _held;
      });

  /// A page more, after the newest one held.
  Future<List<Json>?> newer(Reading reading) => _turn(() async {
        if (!moreBelow || _held.isEmpty) return _held;
        final n = await _after(_held.last['sent_at'] as int);
        if (_left) return null;
        _window = (limit: _held.length + (n['count'] as int), before: n['before'] as int?);
        return _load(reading);
      });

  /// Down to the newest.
  Future<List<Json>?> present() => _turn(() {
        _window = (limit: _page, before: null);
        return _load(null);
      });

  /// To a message ([Far]); the others too, unless that's too many.
  Future<List<Json>?> to(Far there, {Far? also}) => _turn(() async {
        if (also != null) await _reach(also);
        await _reach(there);
        return _left ? null : _load(null);
      });

  Completer<void>? _busy;
  Future<List<Json>?> _turn(Future<List<Json>?> Function() go) async {
    while (_busy != null) {
      await _busy!.future;
    }
    if (_left) return null;
    final mine = _busy = Completer<void>();
    try {
      return await go();
    } finally {
      _busy = null;
      mine.complete();
    }
  }

  Future<Json> _after(int sentAt) async => await _ask('newer_than', {'group': group, 'sent_at': sentAt}) as Json;

  Future<List<Json>> _read(int limit, int? before) async =>
      ((await _ask('messages', {'group': group, 'limit': limit, if (before != null) 'before': before})) as List).cast<Json>();

  /// All that came since a message too, unless that's too many: then as
  /// much on either side of it.
  Future<void> _reach(Far there) async {
    final limit = Pure.jumpLimit(there.depth, moreBelow ? _page : _window.limit);
    if (Pure.held(limit, 0).$2 == limit) {
      _window = (limit: limit, before: null);
      return;
    }
    final n = await _after(there.sentAt);
    _window = (limit: (n['count'] as int) + 1 + _page, before: n['before'] as int?);
  }

  Future<List<Json>?> _load(Reading? reading) async {
    if (moreBelow) {
      final last = (await _read(1, null)).lastOrNull;
      if (_left) return null;
      if (last != null && last['is_me'] == true && newestAt > 0 && last['sent_at'] as int > newestAt) {
        // We wrote: down to it.
        _window = (limit: _page, before: null);
        reading = null;
      }
    } else {
      came = 0;
    }
    var now = await _read(_window.limit, _window.before);
    bool here(Json m) => messageKey(m) == reading?.key;
    var at = reading?.key == null ? -1 : now.indexWhere(here);
    // So many came in that what's being read, scrolled up, is further back
    // than what's shown: show more, or the place is lost (the computer keeps
    // its oldest, app.rs).
    final was = at < 0 && reading?.key != null ? _held.where(here).firstOrNull : null;
    if (was != null && !_left) {
      final depth = await _ask('message_depth', {'group': group, 'author': was['author'], 'sent_at': was['sent_at']}) as int?;
      // Null: it's gone.
      if (depth != null && !_left) {
        await _reach((depth: depth, sentAt: was['sent_at'] as int));
        now = await _read(_window.limit, _window.before);
        at = now.indexWhere(here);
      }
    }
    if (_left) return null;
    if (at < 0 && reading?.newest == true && !moreBelow) at = now.length - 1;
    if (at >= 0) now = _letGo(now, at);
    final last = moreBelow ? (await _read(1, null)).lastOrNull : now.lastOrNull;
    final newest = last?['sent_at'] as int? ?? 0;
    if (moreBelow && newestAt > 0 && newest > newestAt) came += (await _after(newestAt))['others'] as int;
    if (_left) return null;
    newestAt = newest;
    above = await _ask('above', {'group': group}) as Json? ?? _begins;
    return _left ? null : _held = now;
  }

  /// Past three pages, the ends far from the one read ([at]) go.
  List<Json> _letGo(List<Json> now, int at) {
    var (from, to) = Pure.held(now.length, at);
    // `before` can't part two of the same moment.
    while (to < now.length && now[to]['sent_at'] == now[to - 1]['sent_at']) {
      to++;
    }
    if (from == 0 && to == now.length) return now;
    _window = (limit: to - from, before: to < now.length ? now[to]['sent_at'] as int : _window.before);
    return now.sublist(from, to);
  }
}
