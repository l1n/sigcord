// How much work the map's frames are, counted: unlike a frame's time it
// doesn't depend on what else the machine is doing (docs/design/friend-map.md,
// Frames). Read and switched over the VM service in debug and profile
// builds; a release build has neither the counts nor the switch.

import 'dart:convert';
import 'dart:developer';

import 'package:flutter/foundation.dart' show kReleaseMode;

class MapMeter {
  /// Ground paints, pictures made and shown, squares a stand-in filled, and
  /// paths drawn (into pictures, or straight onto the screen).
  static int paints = 0, made = 0, shown = 0, standIns = 0, paths = 0, bytes = 0;

  /// Off, the tiles' lines are drawn anew each frame, to compare with.
  static bool pictures = true;
  static bool _on = false;

  static void listen() {
    if (kReleaseMode || _on) return;
    _on = true;
    registerExtension('ext.sigcord.map', (_, args) async {
      final now = {'paints': paints, 'made': made, 'shown': shown, 'standIns': standIns, 'paths': paths, 'bytes': bytes, 'pictures': pictures};
      paints = made = shown = standIns = paths = 0;
      if (args['pictures'] case final p?) pictures = p == 'true';
      return ServiceExtensionResponse.result(jsonEncode(now));
    });
  }
}
