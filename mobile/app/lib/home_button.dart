// The rail's first button, Signal's own chats (Home): sigcord's icon, or the
// faces of who's waiting there. (The computer's is in its title bar:
// app/title_bar.rs.) Core says who, whose photo may show and where each face
// goes (docs/design/app-badge.md, Who's waiting).

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'dms.dart' show PersonAvatar;
import 'store.dart';
import 'theme.dart';

class HomeButton extends StatelessWidget {
  const HomeButton({super.key, required this.store, required this.home, required this.selected});
  final GuildStore store;

  /// Home, of the store's servers.
  final Json home;
  final bool selected;

  /// The button's side, which core's spots are measured in.
  static const side = 48.0;

  /// Between faces that overlap, in the rail's colour.
  static const _ring = 2.0;

  @override
  Widget build(BuildContext context) {
    // Open, its list beside it says who: no count, and no faces either.
    // The later of five are for the computer's wider one, and have no spot.
    final waiting = selected ? null : ((home['waiting'] as Json?)?['faces'] as List?)?.cast<Json>();
    final faces = [...?waiting?.where((f) => f['spot'] != null)];
    if (faces.isEmpty) {
      return AnimatedContainer(
        key: const ValueKey('home-icon'),
        duration: const Duration(milliseconds: 150),
        width: side,
        height: side,
        decoration: BoxDecoration(
          borderRadius: BorderRadius.circular(selected ? 16 : side / 2),
          // Square, at 4x (scripts/app-icon.py); the computer's too.
          image: const DecorationImage(image: AssetImage('assets/brand/home.png'), fit: BoxFit.cover, filterQuality: FilterQuality.medium),
        ),
      );
    }
    // The newest in front, so last.
    return SizedBox.square(
      dimension: side,
      child: Stack(clipBehavior: Clip.none, children: [for (final f in faces.reversed) _face(f, faces.length > 1 ? _ring : 0)]),
    );
  }

  Widget _face(Json face, double ring) {
    final aci = face['aci'] as String;
    final spot = face['spot'] as Json;
    double at(String side) => (spot[side] as num).toDouble();
    return Positioned(
      key: ValueKey('home-face-$aci'),
      left: at('x') - ring,
      top: at('y') - ring,
      child: DecoratedBox(
        decoration: BoxDecoration(color: Palette.rail, shape: BoxShape.circle),
        child: Padding(
          padding: EdgeInsets.all(ring),
          // Without their ACI it asks for no photo: their initial, in their colour.
          child: PersonAvatar(store: store, name: face['name'] as String, seed: face['photo'] == true ? aci : '', color: avatarColor(aci), radius: at('size') / 2),
        ),
      ),
    );
  }
}
