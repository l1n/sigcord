# signal-guilds design

A Discord-style client (servers, categories, channels, roles, custom emoji,
multiple reactions) whose only backend is ordinary Signal groups. There is
no server of our own: everything travels end-to-end encrypted through Signal,
and people on the official Signal app can still take part.

The design notes live in [`docs/design/`](docs/design/), a file per topic,
so work in parallel doesn't collide in one file. Comments cite a section by
its title or the start of it ("see DESIGN.md, Our own profile"): each title
below links to its section. A new note goes in its topic's file; a new topic
gets its own file and a line here.

- [Mapping](docs/design/overview.md#mapping)
- [Control group protocol (`crates/guild-core/src/control.rs`)](docs/design/control-group-protocol.md)
  - [A moderator's reason (`mod_reason.rs`, `ManifestDelta::reason`)](docs/design/control-group-protocol.md#a-moderators-reason-mod_reasonrs-manifestdeltareason): Kick, Ban and Time Out's, outside the delta's id so older apps still verify
- [Trust model (`manifest.rs`, `engine.rs::accept`)](docs/design/trust-model.md)
- [Reconciliation (`planner.rs`, `client.rs::reconcile`)](docs/design/reconciliation.md)
- [History for new members (`history.rs`)](docs/design/history-for-new-members.md)
- [Relayed posts: follows and webhooks (`webhook.rs`, `engine.rs`)](docs/design/relayed-posts.md)
- [Bridges to Discord (`bridge.rs`, `engine/bridge.rs`, `client/bridge.rs`, guild-admind `--bridge`)](docs/design/bridges.md)
  - [Custom emoji on a bridge (`bridge_emoji.rs`, guild-admind `bridge/emoji.rs` and `bridge/reactions.rs`)](docs/design/bridges.md#custom-emoji-on-a-bridge-bridge_emojirs-guild-admind-bridgeemojirs-and-bridgereactionsrs): a guild's emoji and stickers as the server's sticker packs, and both sides' markup in messages and reactions
  - [Fletcher's half of bridged emoji](docs/design/bridges-fletcher-emoji.md): a proposal, not built
- [Reactions (`reactions.rs`)](docs/design/reactions-and-gifs.md#reactions-reactionsrs)
- [Backends (`backend.rs`)](docs/design/overview.md#backends-backendrs)
- [Calls (`BackendEvent::Call`, `guild_core::calls`, `crates/guild-calls`)](docs/design/calls.md)
- [Vanity names and discovery (`Manifest::vanity`, `listing`, `directories`)](docs/design/vanity-and-discovery.md)
- [Favourite GIFs (`Client::save_gif`)](docs/design/reactions-and-gifs.md#favourite-gifs-clientsave_gif)
- [Signal's chat organisation (`chats.rs`, `Backend::chat_organisation`)](docs/design/chat-organisation.md)
- [Sending to groups on presage (`guild-presage/src/group_send.rs`)](docs/design/presage-sending-and-linking.md#sending-to-groups-on-presage-guild-presagesrcgroup_sendrs)
- [What a linked device restores (`restore.rs`, `chats.rs`, `transfer.rs`)](docs/design/presage-sending-and-linking.md#what-a-linked-device-restores-restorers-chatsrs-transferrs)
- [Our own profile (`my_profile.rs`, `Backend::set_profile`)](docs/design/own-profile.md)
- [Friend map (`guild_core::friend_map`, `crates/guild-map`)](docs/design/friend-map.md)
- [Scale and storage (`store.rs`, `engine.rs`, `planner.rs`)](docs/design/scale-and-storage.md)
- [Broken sessions and retry receipts (guild-presage `session_lock.rs`, `retry.rs`, `send_log.rs`, `tap.rs`)](docs/design/broken-sessions.md) (cited as "Broken sessions and retry receipts")
- [Android updates through a Signal group (`lib/updates.dart`, `Updater.kt`)](docs/design/updates.md#android-updates-through-a-signal-group-libupdatesdart-updaterkt) (cited as "Updates")
  - [One watcher, in core (`crates/guild-core/src/updates.rs`)](docs/design/updates.md#one-watcher-in-core-cratesguild-coresrcupdatesrs): reading posts and update.json, joining, hiding, looking and downloading, once for every app
  - [Installing by itself (`AutoUpdate.kt`)](docs/design/updates.md#installing-by-itself-autoupdatekt): with no tap where Android allows it, when nobody loses anything
  - [The move (`Move.kt`, `lib/move.dart`)](docs/design/updates.md#the-move-movekt-libmovedart): from the old Android package to `app.sigcord`
- [Mac updates through the same group (`apps/desktop/src/updates/`, `publish-update.sh`)](docs/design/updates.md#mac-updates-through-the-same-group-appsdesktopsrcupdates-publish-updatesh)
- [iOS: a notice, not an install (`lib/updates_ios.dart`, `scripts/ios-adhoc.sh`)](docs/design/updates.md#ios-a-notice-not-an-install-libupdates_iosdart-scriptsios-adhocsh)
- [The developer bot (`scripts/bot.sh`, `bot-remote.sh`, guild-admind `--devbot`)](docs/design/updates.md#the-developer-bot-scriptsbotsh-bot-remotesh-guild-admind---devbot)
- [Google Play: the play build, release keys, moving testers, policy (`docs/release/google-play.md`)](docs/release/google-play.md)
- [Name and look: sigcord](docs/design/look-and-themes.md#name-and-look-sigcord)
- [Notifications on Android (`Notify.kt`, `lib/notify.dart`)](docs/design/android-notifications.md)
- [Notifications, one rule (`notify_fold.rs`, `engine.rs::maybe_notify`, `app/notify.rs`, `lib/notify.dart`)](docs/design/notifications.md) (cited as "Notifications, one rule"); [our own status](docs/design/notifications.md#our-own-status-presencersmy_view-clientmy_presence_view) and [the switcher's recents](docs/design/notifications.md#quick-switcher-recents-switcherrecent-clientnote_visit)
- [Targeting Android 16, API 36 (`app/build.gradle`, `lib/system_bars.dart`)](docs/design/android-target-sdk.md): edge to edge, back, background rules, 16 KB pages
- [Themes (`apps/desktop/src/theme.rs`, `mobile/app/lib/theme.dart`)](docs/design/look-and-themes.md#themes-appsdesktopsrcthemers-mobileapplibthemedart)
- [Navigation (`switcher.rs`, `app/keys.rs`, `app/spots.rs`, `lib/trays.dart`, `lib/quick_react.dart`, `lib/server_sheet.dart`, `engine/unread.rs`, `engine/acted.rs`, `app/unread.rs`, `lib/jump.dart`, `engine/inbox.rs`, `app/history.rs`)](docs/design/navigation.md)
- [Mobile toolchain (`mobile/app`)](docs/design/mobile-toolchain.md) (why each Flutter Material import carries a "kept on purpose" ignore)
- [Sending files (`outbox.rs`, `client/sending.rs`, `Backend::send_tracked`)](docs/design/sending-files.md)
- [Spam checks (`challenge.rs`, `client/challenge.rs`, `Backend::answer_challenge`, `lib/captcha.dart`, `app/captcha.rs`)](docs/design/spam-checks.md) (cited as "Spam checks")
- [Sending texts (`start_text`, `outbox::Turn`)](docs/design/sending-files.md#texts-start_text)
- [What we type, and @mentions (`client/prepare_text.rs`, `mention.rs`, guild-ffi `mention.rs`, `lib/mention_field.dart`, `app/mention.rs`)](docs/design/composing.md) (cited as "What we type")
- [The message view (`views/message.rs`, `engine/message_actions.rs`, `rich.rs`, `media::kind`, `lib/message_view.dart`)](docs/design/message-view.md) (cited as "The message view")
- [Unsent messages kept across restarts (`outbox::Saved`, `Store::put_send`)](docs/design/sending-files.md#kept-across-restarts-outboxsaved-storeput_send)
- [Notification replies and thread replies through the outbox (`send_outcome`, `start_in_thread`)](docs/design/sending-files.md#notification-replies-and-threads)
- [Pasting pictures (`app/paste.rs`, `lib/paste.dart`, `ClipboardPictures.kt`)](docs/design/sending-files.md#pasting-pictures-apppasters-libpastedart-clipboardpictureskt)
- [Debug log (`crates/guild-log`, `lib/debug_log.dart`, `app/debug_log.rs`)](docs/design/debug-log.md) (cited as "Debug log")
  - [Shake to open (`lib/shake.dart`, `Shake.kt`, `AppDelegate.swift`)](docs/design/debug-log.md#shake-to-open-libshakedart-shakekt-appdelegateswift): the phone's shake, and Help → Debug Log on the desktop
- [Image viewer (`lib/image_viewer.dart`, `lib/emoji_info.dart`, `app/viewer.rs`)](docs/design/image-viewer.md) (cited as "Image viewer")
- [View-once media (`engine/view_once.rs`, `client/view_once.rs`, guild-presage `view_once.rs`, `lib/view_once.dart`, `app/view_once.rs`)](docs/design/view-once.md) (cited as "View-once media")
- [Videos and GIFs (`crates/guild-core/src/media.rs`, `client/play.rs`, `apps/desktop/src/player.rs`, `app/playback.rs`, `lib/player.dart`, `Player.kt`, `Player.swift`)](docs/design/videos-and-gifs.md) (cited as "Videos and GIFs")
- [Viewed receipts (`engine/viewed.rs`, `client/viewed.rs`, guild-presage `viewed.rs`, guild-ffi `viewed.rs`, `lib/viewed.dart`, `app/viewed.rs`)](docs/design/viewed-receipts.md) (cited as "Viewed receipts")
- [Slow networks (`cdn.rs`, `client/fetch_later.rs`, guild-presage `cdn.rs` and `pack_list.rs`, guild-ffi `lanes.rs`, `lib/lanes.dart`, `lib/unreachable.dart`)](docs/design/slow-networks.md) (cited as "Slow networks")
- [Recent emoji and quick reactions (`emoji_use.rs`, `client/emoji_use.rs`, guild-ffi `emoji_use.rs`, `app/emoji_use.rs`, `lib/emoji_use.dart`)](docs/design/recent-emoji.md) (cited as "Recent emoji and quick reactions")
- [Emoji picker search (`emoji/search.rs`, guild-ffi `emoji_search.rs`, `app/emoji_search.rs`, `lib/emoji.dart`)](docs/design/emoji-search.md)
- [Stickers (`client/stickers.rs`, `sticker_art.rs`, `views/sticker_pack.rs`, `app/stickers.rs`, `lib/sticker_panel.dart`, `lib/sticker_pack.dart`, `lib/sticker_hold.dart`)](docs/design/stickers.md) (cited as "Stickers")
- [Making sticker packs (`sticker_maker/`, `client/sticker_maker.rs`, guild-ffi `sticker_maker.rs`, `app/sticker_maker.rs`, `lib/sticker_maker.dart`; Remove background's model in `assets/cutout/`)](docs/design/sticker-maker.md) (cited as "Making sticker packs")
- [What official Signal sends (`special.rs`, guild-presage `mapping/special.rs`, `app/special.rs`, `lib/special.dart`)](docs/design/signal-only-content.md) (cited as "What official Signal sends")
- [Stories (`stories.rs`, `engine/stories.rs`, `client/stories.rs`, guild-presage `stories.rs` and `mapping/stories.rs`, guild-ffi `stories.rs`, `app/stories/`, `lib/stories/`)](docs/design/stories.md) (cited as "Stories")
- [Groups in common (`engine/in_common.rs`, `client/in_common.rs`, guild-ffi `in_common.rs`, `app/in_common.rs`, `lib/in_common.dart`)](docs/design/groups-in-common.md) (cited as "Groups in common")
- [Reporting (`report.rs`, `client/reports.rs`, `client/report_spam.rs`, guild-presage `report_spam.rs` and `spam_token.rs`, guild-ffi `reports.rs`, `app/reports.rs`, `lib/reports.dart`)](docs/design/reporting.md) (cited as "Reporting")
- [Shared logic: core decides, the apps draw (guild-ffi `pure.rs`, `lib/pure.dart`, `tests/vectors/`, guild-ffi `tests/dart_logic.rs`)](docs/design/shared-logic.md) (cited as "Shared logic")
- [One update at a time (`apps/desktop/src/app.rs`, `app/clicks_ui_tests.rs`)](docs/design/desktop-structure.md) (cited as "One update at a time"): never read the desktop app's handle inside its own update
- [Limits](docs/design/overview.md#limits)
