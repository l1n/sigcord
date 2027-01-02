// A picture that couldn't load because Signal's file servers don't answer
// here (an airplane's messaging-only Wi-Fi, say; see DESIGN.md, Slow
// networks): a calm note in its place, not an endless spinner. Texts still
// go meanwhile. Tapping tries every failed picture again at once; they also
// try again by themselves when the connection comes back.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'store.dart';
import 'theme.dart';
import 'pure.dart';

class CantLoadHere extends StatelessWidget {
  const CantLoadHere({super.key, required this.store, this.width = 220, this.height = 160});
  final GuildStore store;
  final double width;
  final double height;

  @override
  Widget build(BuildContext context) {
    return Semantics(
      button: true,
      label: Pure.chat('media', 'unreachable_said'),
      excludeSemantics: true,
      onTap: store.retryFiles,
      child: Material(
        color: Palette.on(context).sidebar,
        borderRadius: BorderRadius.circular(8),
        child: InkWell(
          borderRadius: BorderRadius.circular(8),
          onTap: store.retryFiles,
          child: SizedBox(
            width: width,
            height: height.clamp(100.0, 320.0),
            child: Padding(
              padding: const EdgeInsets.all(8),
              child: Column(mainAxisAlignment: MainAxisAlignment.center, children: [
                Icon(Icons.cloud_off_rounded, size: 26, color: Palette.muted),
                const SizedBox(height: 6),
                Text(Pure.chat('media', 'unreachable'),
                    textAlign: TextAlign.center, maxLines: 2, style: TextStyle(fontSize: 13, color: Palette.muted)),
                Text(Pure.chat('media', 'tap_to_retry'), style: TextStyle(fontSize: 12, color: Palette.link)),
              ]),
            ),
          ),
        ),
      ),
    );
  }
}
