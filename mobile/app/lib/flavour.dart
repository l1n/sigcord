// Which build this is, by who hands it out: ours, Google Play's or Apple's
// App Store's. What that changes is core's to say (guild_core::flavour);
// this only knows the name the build was given.

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart' show appFlavor;

import 'pure.dart';

/// Android's product flavour (app/build.gradle), or what `./dev ios-store`
/// gives an iPhone build; '' is ours.
const String buildFlavour = appFlavor ?? String.fromEnvironment('SG_FLAVOUR');

/// {updates, demo}: whether it updates itself, and offers the demo.
Map<String, dynamic> flavourShows({String name = buildFlavour, bool release = kReleaseMode}) =>
    (Pure.call('flavour', {'name': name, 'release': release}) as Map).cast<String, dynamic>();
