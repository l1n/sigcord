import 'pure.dart';

/// When to look into each group's call (who's in it), as the desktop
/// does: each look is a request to Signal's call server. Every 30 s while
/// they answer; while they keep failing, twice as long after each failure,
/// up to 10 minutes (core's `peek_wait`), so a server that turns us away
/// isn't asked every 30 s for hours.
class PeekPacer {
  PeekPacer({DateTime Function()? now}) : _now = now ?? DateTime.now;
  final DateTime Function() _now;
  final _at = <String, DateTime>{};
  final _failed = <String, int>{};

  /// Whether [group] may be looked into now; if so, it's noted as asked.
  /// [force]: now, unless its looks have been failing.
  bool take(String group, {bool force = false}) {
    final last = _at[group];
    final failed = _failed[group] ?? 0;
    if (last != null && (!force || failed > 0) && _now().difference(last) < Duration(milliseconds: Pure.peekWait(failed))) return false;
    _at[group] = _now();
    return true;
  }

  /// How the look went: a failure makes the next wait longer; an answer,
  /// back to every 30 s.
  void answered(String group, {required bool ok}) {
    if (ok) {
      _failed.remove(group);
    } else {
      _failed[group] = (_failed[group] ?? 0) + 1;
    }
  }
}
