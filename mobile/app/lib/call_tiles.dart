// How a group call's people share the screen (call_ui.dart).
import 'dart:math' as math;
import 'dart:ui' show Size;

/// Round the tiles, and between them.
const callTileEdge = 18.0, callTileGap = 12.0;

/// How many of [n] people to a row in [room], and how wide a tile is for its
/// height. All of them show at once if that leaves the tiles no flatter than
/// a third wider than high: on a short screen a second row used to lie half
/// under the buttons, faces cut and names out of sight. Otherwise they keep
/// their shape, and scroll.
({int columns, double aspect}) callTiles(int n, Size room, {double aspect = 0.95}) {
  final columns = n <= 4 && aspect > 0.9 ? 2 : 3;
  final rows = (n / columns).ceil();
  final wide = (room.width - 2 * callTileEdge - callTileGap * (columns - 1)) / columns;
  // A gap under the last row too.
  final high = room.height / math.max(rows, 1) - callTileGap;
  final fits = high <= 0 ? double.infinity : wide / high;
  return (columns: columns, aspect: fits > aspect && fits <= 4 / 3 ? fits : aspect);
}
