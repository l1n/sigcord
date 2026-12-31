# The Mac App Store's build (`flavour.rs`, `scripts/mac-store.sh`, `installed.rs`, `updates/none.rs`)

The same desktop app as we hand out, but for what Apple requires: no
updater of its own, and its sandbox. How to build it, and what only the
owner can do: docs/release/apple.md.

`guild_core::flavour` says what a store's build shows, on every system.
On the Mac the updater isn't hidden but left out: the `app-store` feature
swaps `updates/` for `updates/none.rs`, whose functions do nothing, so the
rest of the app calls them as ever. What the updater shared with the rest
(which app this is, opening it again after it quits) is in `installed.rs`.

It's one build, not another program: nothing else in the code asks which
it is. Where the sandbox stopped something, the fix is in the code both
run. It's a debug build with optimised dependencies, for Apple silicon,
as the one we hand out.

## The Mac's sandbox

`apps/desktop/store.entitlements` asks for six things, each with why: the
network both ways (a call's sound and video arrive on UDP ports we open,
which the sandbox counts as serving), camera, microphone, location, and
the files the person picks.

`./dev mac-store try` runs the app in it on the demo, with a bundle id and
a home folder of its own, and lists what the sandbox refused.
`SG_TRY_SHOTS` draws `./dev shots`' states in there.

What was looked at, on the demo and with a small program of its own
(macOS 26, 2026-12-27):

| | In the sandbox |
|---|---|
| Icons | **All missing.** Nothing to do with the sandbox: a debug build read them from the cargo folder of the Mac that built it, so the app we hand out had none on anybody else's. Now in the binary (`rust-embed`'s `debug-embed`) |
| Making a backup | **Refused.** The save panel gives us the file they chose and nothing beside it, where core wrote `<name>.part` first. Now, where that's refused, it's made in our own folder and then moved over the chosen file (`backup::part_file`, `put`), which is allowed |
| Calls | Opening a UDP port is refused without the network server entitlement, so we ask for it |
| Link Again's restart (`installed.rs`) | Works: the shell left waiting outlives us, and `open -n` starts the app again |
| `afplay`, `afinfo`, `kill`, `scutil`, `defaults`, `plutil` | All run, and get the same sandbox: they can play and read what we can |
| Pasted files | Open: the clipboard brings leave to read them, also under the old type name GPUI asks for. A dropped file should come the same way, but wasn't tried |
| Saving a picture, a template, a recap | Straight into the chosen file, so nothing to change. What we write anywhere is marked quarantined, as a browser's downloads are |
| Our folders | `~/Library/Containers/app.sigcord/Data/Library/...`, the debug log too; Downloads in there leads to the real one, where the save panel starts |
| `com.apple.screenIsLocked` | A notification posted under a name from outside the sandbox arrives. The real one wasn't waited for |
| The demo | Refused nothing, and needs no network: it ran the same, map included, with that taken away |

**Not tried**, since each asks the person at the Mac something, or needs a
real account: the open and save panels themselves (the probe was given
what a panel gives), dragging a file in, notifications, camera,
microphone, location, the screen sharing picker, the login keychain, and
real calls. All go through documented API with the entitlement Apple asks
for. Try them in the first TestFlight build.

### GPUI's private API

Apple allows documented API only (guideline 2.5.1). GPUI's Mac part
(`gpui-pre-macos` 0.3.16, `src/window.rs`) uses five names that aren't:

| Name | For | Without it |
|---|---|---|
| `_opaqueRectForWindowMoveWhenInTitlebar` (overridden) | keeps macOS from dragging the window by what's drawn in its title bar | such a drag moves the window |
| `_windowRestorationOptions` (overridden) | a window reopening in its own Space, macOS 15 and later | it opens in the Space in front |
| `_zoomFill:` (called if it's there) | double click on the title bar, where the person set that to Fill | `zoom:`, which it already falls back to |
| `_windowResizeNorthWestSouthEastCursor`, `_windowResizeNorthEastSouthWestCursor` | the pointer on two diagonal edges | the plain arrow; macOS 15 has a documented one |

None of them does anything the app needs. They're strings in the binary,
so a scan can find them. Leaving them out takes our own copy of that
crate, as for Windows and Linux (`third_party/`): a decision of its own,
not made.

Ours: `toid`, an attribute of a Secure Enclave key (guild-keystore,
`apple.rs`), which an app signed by a team, as a store's is, never uses;
and the notification `com.apple.screenIsLocked` (`app_lock/mac.rs`), whose
name Apple doesn't document, received through a documented center. Without
it App lock would still lock as the Mac sleeps or changes user.

## Moving an existing install to the store's

Somebody with the Mac app we hand out can have the store's instead. To
macOS and to Signal it's another app: another bundle id, its own home
folder, which it can't see out of, and so another linked device.

**The way across is a new link and a backup**, as for Android's move
(updates.md, The move), and everything it takes is in both apps today:

1. In the old app: Settings › Create backup…, and keep the recovery key.
2. Install the store's, open it, and link it. Signal allows five linked
   devices: with none free, the old one has to go first (after its backup).
3. It asks "Restore from a backup?" (`LinkProgress::OfferRestore`): the
   file and the key. Core takes only the same account's, only into an
   install with nothing in it (`Client::restore_backup`).
4. Quit the old app, delete it, and remove it in Signal's Linked devices.

What comes along is what a backup has: servers, settings, message history.
Not scheduled messages (the backup says so first), and no key of Signal's.
Nor the key to the old one's encrypted files (encryption-at-rest.md): a
backup has its own, and each app makes one for itself, so it doesn't matter
that they keep it in different places.

**Never the old one's files.** Two copies of one device would each go on
from the same place in every encrypted conversation: the first to send
spoils the other's sessions, and messages stop opening on both. So the
store's app doesn't look for the old folder, and mustn't get a
`container-migration.plist`, with which macOS would move a named folder
into the sandbox by itself.

**Not built**: the old app offering it, as Android's bridge does. It could
say "sigcord is on the App Store" on the update banner, make the backup,
and open it in the new app (`open -b app.sigcord backup.sgbackup`, which
also lets the sandbox read that one file), with the key to paste; the new
one would tell the old one it's done, and the old one stop
(`Leaving::Move` has the words). That's worth making once there's an app
in the store to move to. Until then both can be on one Mac, side by side,
as two devices.
