// iOS Ad Hoc builds hear of newer ones through Android's update group
// (updates.dart). iOS can't install an app from inside one, so the post
// carries the install page's address instead of a file:
//
//   sigcord update ios 1.2.3 (612193923)
//   https://example.org/sigcord/
//
// (scripts/ios-adhoc.sh prints it) and the banner's Install opens that page
// in Safari, where iOS asks. The number is the build's CFBundleVersion. Only
// builds made by `./dev ios-adhoc` know theirs (SG_ADHOC_BUILD), so only they
// join the group and look. Core reads the post (guild_core::updates, as for
// every app). See DESIGN.md, "Updates", and docs/release/ios-ad-hoc.md.

/// This build's number when `./dev ios-adhoc` made it, else 0 (no notice).
const adhocBuild = int.fromEnvironment('SG_ADHOC_BUILD');
