// Android's updater on the demo, for trying it on an emulator with no real
// account (SG_OPEN=update-demo in debug and profile builds; run by
// scripts/update-itest.sh, `./dev itest android update`). The demo makes a
// publisher and an update group we're in (guild-ffi's update_demo.rs); the
// updater watches that group as it would the real one; then the publisher
// posts what the test put beside the app's downloads, in
// <cache>/update-demo/posts.json:
//
//   [{"body": "sigcord update 1.0.1 (2002)", "apk": "b.apk"}, ...]
//
// each APK in the same folder. See DESIGN.md, "Updates". A file "stay"
// there turns Stay connected on first, as a linked account has it, so an
// update installing itself can be seen to bring it back.

import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';

import 'background.dart';
import 'store.dart';
import 'updates.dart';

Future<void> openUpdateDemo(GuildStore store) async {
  final g = await store.guild.call('demo_update_group') as Json;
  // Read by core as assets/update.json is.
  final config = UpdateConfig(jsonEncode({
    'invite_link': g['link'],
    'publishers': [g['publisher']]
  }));
  await store.updates.start(demo: config);
  final downloads = await store.updates.native.dir();
  if (downloads == null) return debugPrint('SGUPDATE no folder');
  final dir = '${File(downloads).parent.path}/update-demo';
  if (await File('$dir/stay').exists()) await NativeBackground.setStay(true);
  final f = File('$dir/posts.json');
  final posts = await f.exists() ? (jsonDecode(await f.readAsString()) as List).cast<Json>() : <Json>[];
  for (final p in posts) {
    final apk = p['apk'] as String?;
    await store.guild.call('demo_update_post', {'body': p['body'], if (apk != null) 'path': '$dir/$apk'});
  }
  // The test reads this from the log: posted, and what the updater made
  // of it once core has looked (it does 300 ms after a post).
  await Future<void>.delayed(const Duration(seconds: 2));
  final o = store.updates.offer;
  debugPrint('SGUPDATE ready installed=${store.updates.installed} offer=${o == null ? 'none' : '${o.name} (${o.code})'} posts=${posts.length} auto=${store.updates.auto}');
}
