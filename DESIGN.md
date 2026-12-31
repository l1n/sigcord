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
- [Control group protocol (`crates/guild-core-base/src/control.rs`)](docs/design/control-group-protocol.md)
  - [A moderator's reason (`mod_reason.rs`, `ManifestDelta::reason`)](docs/design/control-group-protocol.md#a-moderators-reason-mod_reasonrs-manifestdeltareason): Kick, Ban and Time Out's, outside the delta's id so older apps still verify
- [Trust model (`manifest.rs`, `engine.rs::accept`)](docs/design/trust-model.md)
- [Reconciliation (`planner.rs`, `client.rs::reconcile`)](docs/design/reconciliation.md)
- [History for new members (`history.rs`)](docs/design/history-for-new-members.md)
- [Deleting a server (`delete_server.rs`, `engine/deleted.rs`, `client/delete_server.rs`, guild-admind `bridge/own.rs`)](docs/design/deleting-servers.md) (cited as "Deleting a server"): the owner empties and leaves every group; members' sigcord forgets it
- [Relayed posts: follows and webhooks (`webhook.rs`, `engine.rs`)](docs/design/relayed-posts.md)
- [Bridges to Discord (`bridge.rs`, `engine/bridge.rs`, `client/bridge.rs`, guild-admind `--bridge`)](docs/design/bridges.md)
  - [Custom emoji on a bridge (`bridge_emoji.rs`, guild-admind `bridge/emoji.rs` and `bridge/reactions.rs`)](docs/design/bridges.md#custom-emoji-on-a-bridge-bridge_emojirs-guild-admind-bridgeemojirs-and-bridgereactionsrs): a guild's emoji and stickers as the server's sticker packs, and both sides' markup in messages and reactions
  - [Fletcher's half of bridged emoji](docs/design/bridges-fletcher-emoji.md): a proposal, not built
- [Reactions (`reactions.rs`)](docs/design/reactions-and-gifs.md#reactions-reactionsrs)
- [Who reacted (`views/people.rs`, `app/people.rs`, `lib/people_sheet.dart`)](docs/design/reactions-and-gifs.md#who-reacted-viewspeoplers-apppeoplers-libpeople_sheetdart)
- [Backends (`backend.rs`)](docs/design/overview.md#backends-backendrs)
- [Calls (`BackendEvent::Call`, `guild_core::calls`, `crates/guild-calls`)](docs/design/calls.md)
- [Vanity names and discovery (`Manifest::vanity`, `listing`, `directories`)](docs/design/vanity-and-discovery.md)
- [Favourite GIFs (`Client::save_gif`)](docs/design/reactions-and-gifs.md#favourite-gifs-clientsave_gif)
- [Server folders (`server_folders.rs`)](docs/design/server-folders.md): the server list's order and folders, the same on all our own devices
- [Signal's chat organisation (`chats.rs`, `Backend::chat_organisation`)](docs/design/chat-organisation.md)
- [Sending to groups on presage (`guild-presage/src/group_send.rs`)](docs/design/presage-sending-and-linking.md#sending-to-groups-on-presage-guild-presagesrcgroup_sendrs)
- [The way in (`guild_core::entry`, `linking`, `lib/entry/`, desktop `link.rs`)](docs/design/linking.md): linking's steps and words, codes that last 90 seconds, the computer that shows the phone's
- [What a linked device restores (`restore.rs`, `chats.rs`, `transfer.rs`)](docs/design/presage-sending-and-linking.md#what-a-linked-device-restores-restorers-chatsrs-transferrs)
- [Names of people we've just met (guild-presage `names.rs`, `engine/names.rs`)](docs/design/names.md): after their first message, or as they join a group; new keys, new names
- [Our own profile (`my_profile.rs`, `Backend::set_profile`)](docs/design/own-profile.md)
- [Friend map (`guild_core::friend_map`, `crates/guild-map`)](docs/design/friend-map.md)
- [Scale and storage (`store.rs`, `engine.rs`, `planner.rs`)](docs/design/scale-and-storage.md)
- [Importing Signal's own backup (`backup_import.rs`, `transfer/backup.rs`)](docs/design/signal-backup-import.md)
- [Encryption at rest (`at_rest`, `crates/guild-keystore`)](docs/design/encryption-at-rest.md): what we keep on a device, encrypted; built, switched off
- [App lock, hiding sigcord, the incognito keyboard (`app_lock.rs`, guild-ffi `app_lock.rs`, `lib/app_lock.dart`, `AppLock.kt`, `AppLock.swift`, desktop `app_lock.rs`)](docs/design/app-lock.md): the system's own check before anything shows, what a locked sigcord says and does, and what each system can hide
- [Broken sessions and retry receipts (guild-presage `session_lock.rs`, `retry.rs`, `send_log.rs`, `tap.rs`, `sessions_tests.rs`)](docs/design/broken-sessions.md) (cited as "Broken sessions and retry receipts")
- [Android updates through a Signal group (`lib/updates.dart`, `Updater.kt`)](docs/design/updates.md#android-updates-through-a-signal-group-libupdatesdart-updaterkt) (cited as "Updates")
  - [One watcher, in core (`crates/guild-core/src/updates.rs`)](docs/design/updates.md#one-watcher-in-core-cratesguild-coresrcupdatesrs): reading posts and update.json, joining, hiding, looking and downloading, once for every app
  - [Installing by itself (`AutoUpdate.kt`)](docs/design/updates.md#installing-by-itself-autoupdatekt): with no tap where Android allows it, when nobody loses anything
  - [The move (`Move.kt`, `lib/move.dart`)](docs/design/updates.md#the-move-movekt-libmovedart): from the old Android package to `com.noblejury.sigcord`
- [Mac updates through the same group (`apps/desktop/src/updates/`, `publish-update.sh`)](docs/design/updates.md#mac-updates-through-the-same-group-appsdesktopsrcupdates-publish-updatesh)
  - [Linux and Windows from the same group (`folder.rs`, `relaunch.rs`, `idle.rs`, `publish-update-desktop.sh`)](docs/design/updates.md#linux-and-windows-from-the-same-group-folderrs-relaunchrs-idlers-publish-update-desktopsh): a zip of the app's folder, Windows' swap by entries, the old build as the relaunch, idle time per system
- [iOS: a notice, not an install (`lib/updates_ios.dart`, `scripts/ios-adhoc.sh`)](docs/design/updates.md#ios-a-notice-not-an-install-libupdates_iosdart-scriptsios-adhocsh)
- [The developer bot (`scripts/bot.sh`, `bot-remote.sh`, guild-admind `--devbot`)](docs/design/updates.md#the-developer-bot-scriptsbotsh-bot-remotesh-guild-admind---devbot)
- [iPhone sign-ups: a UDID from Safari to an installed build (`devbot/signup/`, `iossync/`, `./dev ios-adhoc sync`)](docs/design/ios-signup.md); deploying it: [docs/release/ios-signup.md](docs/release/ios-signup.md)
- [Google Play: the play build, release keys, moving testers, policy (`docs/release/google-play.md`)](docs/release/google-play.md)
- [Apple: TestFlight and the App Store, iPhone and Mac: what's ready, what only the owner can do (`./dev ios-store`, `./dev mac-store`)](docs/release/apple.md)
- [Name and look: sigcord](docs/design/look-and-themes.md#name-and-look-sigcord)
- [Notifications on Android (`Notify.kt`, `lib/notify.dart`)](docs/design/android-notifications.md)
- [The app badge (`engine/app_badge.rs`, guild-ffi `app_badge.rs`, `lib/app_badge.dart`)](docs/design/app-badge.md) (cited as "The app badge"): the Dock's, the launcher's and the home screen's one number, core's
  - [Who's waiting (`engine/waiting.rs`, `views/waiting.rs`, `app/title_bar.rs`, `lib/home_button.dart`)](docs/design/app-badge.md#whos-waiting-enginewaitingrs-viewswaitingrs-apptitle_barrs-libhome_buttondart): the faces on Home's button
- [The desktop's title bar (`app/title_bar.rs`)](docs/design/title-bar.md): ours to draw, with Home in it
- [Notifications, one rule (`notify_fold.rs`, `engine.rs::maybe_notify`, `app/notify.rs`, `lib/notify.dart`)](docs/design/notifications.md) (cited as "Notifications, one rule"); [reactions to your messages](docs/design/notifications.md#reactions-to-your-messages-enginereaction_notesrs-notify_foldreactionsrs), [what a tap opens](docs/design/notifications.md#what-a-tap-opens-enginearrivers-libnotifydart-libarrivedart-mainactivitykt-appreadingrs), [another device in use](docs/design/notifications.md#another-device-in-use-engineelsewherers-notificationwait-notify_foldelsewhere_ms), [read somewhere else](docs/design/notifications.md#read-somewhere-else-engineread_notesrs-foldedgone-shownquiet), [mute and notification menus](docs/design/notifications.md#mute-and-notification-menus-notify_menurs-appnotify_menurs-libnotify_menudart), [our own status](docs/design/notifications.md#our-own-status-presencersmy_view-clientmy_presence_view) and [the switcher's recents](docs/design/notifications.md#quick-switcher-recents-switcherrecent-clientnote_visit)
- [Notification profiles (`notify_profiles.rs`, `engine/notify_profiles.rs`, `client/notify_profiles.rs`, guild-presage and guild-ffi `notify_profiles.rs`, `app/notify_profiles.rs`, `lib/notify_profiles.dart`)](docs/design/notification-profiles.md) (cited as "Notification profiles"): Signal's read, ours told to our own devices, which one is on, and what it holds back
- [Targeting Android 16, API 36 (`app/build.gradle`, `lib/system_bars.dart`)](docs/design/android-target-sdk.md): edge to edge, back, background rules, 16 KB pages
- [Themes (`apps/desktop/src/theme.rs`, `mobile/app/lib/theme.dart`)](docs/design/look-and-themes.md#themes-appsdesktopsrcthemers-mobileapplibthemedart)
- [Chat colours and wallpapers (`chat_style/`, `engine/chat_style.rs`, `client/chat_style.rs`, `app/chat_style.rs`, `lib/chat_style.dart`)](docs/design/chat-colours.md): what a chat's colour is without bubbles, whose choice counts, a photo's own copy, and how words stay readable on anything
- [Navigation (`switcher.rs`, `app/keys.rs`, `app/spots.rs`, `lib/trays.dart`, `lib/quick_react.dart`, `lib/server_sheet.dart`, `engine/unread.rs`, `engine/acted.rs`, `app/unread.rs`, `lib/jump.dart`, `engine/inbox.rs`, `app/history.rs`)](docs/design/navigation.md)
  - [Mark Unread (`mark_unread.rs`, `engine/mark_unread.rs`, `client/mark_unread.rs`, guild-ffi `mark_unread.rs`, `app/mark_unread.rs`, `lib/mark_unread.dart`)](docs/design/navigation.md#mark-unread-mark_unreadrs-enginemark_unreadrs-clientmark_unreadrs-guild-ffi-mark_unreadrs-appmark_unreadrs-libmark_unreaddart) (cited as "Mark Unread"): from a message, Discord's; from a chat's menu, Signal's; unread while it's open, until the next visit; nothing sent
  - [When a chat is read (`engine/read_at_newest.rs`, `client/mark_unread.rs`, `app/reading.rs`, `lib/store.dart`, `lib/read_at_newest.dart`)](docs/design/navigation.md#when-a-chat-is-read-engineread_at_newestrs-clientmark_unreadrs-appreadingrs-libstoredart-libread_at_newestdart): as it opens, or only at its newest message; the NEW line on coming back
  - [A server's and a channel's menus (`app/rail_menu.rs`, `app/chan_manage.rs`, `lib/server_sheet.dart`, `lib/admin.dart`)](docs/design/navigation.md#a-servers-and-a-channels-menus-apprail_menurs-appchan_managers-libserver_sheetdart-libadmindart): the rail's right-click is the phone's long-press sheet; a channel's has Edit, Permissions and Delete, by core's flags
- [Mobile toolchain (`mobile/app`)](docs/design/mobile-toolchain.md) (why each Flutter Material import carries a "kept on purpose" ignore)
- [Sending files (`outbox.rs`, `client/sending.rs`, `Backend::send_tracked`)](docs/design/sending-files.md)
- [Taking the location out of what we send (`clean_media/`, `client/clean_files.rs`, guild-presage `upload.rs`)](docs/design/clean-media.md) (cited as "Taking the location out of what we send"): what stays in each kind of file, where it's done, and a photo's own name
- [Spam checks (`challenge.rs`, `client/challenge.rs`, `Backend::answer_challenge`, `lib/captcha.dart`, `app/captcha.rs`)](docs/design/spam-checks.md) (cited as "Spam checks")
- [Sending texts (`start_text`, `outbox::Turn`)](docs/design/sending-files.md#texts-start_text)
- [What we type, and @mentions (`client/prepare_text.rs`, `mention.rs`, guild-ffi `mention.rs`, `lib/mention_field.dart`, `app/mention.rs`)](docs/design/composing.md) (cited as "What we type")
  - [Enter and new lines (`engine/enter_key.rs`, `rich/source.rs`, `lib/enter_key.dart`, `app/message_box.rs`)](docs/design/composing.md#enter-and-new-lines-engineenter_keyrs-richsourcers-libenter_keydart-appmessage_boxrs): what Enter does, and what an edit opens on
  - [Typed shortcuts and emoji suggestions (`typed_shortcut.rs`, `emoji/complete.rs`, `composer_lists`)](docs/design/composing.md#typed-shortcuts-and-emoji-suggestions-typed_shortcutrs-clienttyped_shortcutrs-emojicompleters-appcomposer_listsrs-libcomposer_listsdart): `+:emoji:` reacts to the newest message, `s/old/new` edits your last, `:` lists emoji, in threads too
  - [The attach menu (`attach_menu.rs`, `app/attach_menu.rs`, `lib/attachments.dart`)](docs/design/composing.md#the-attach-menu-attach_menurs-appattach_menurs-libattachmentsdart): a chat's and a thread's, and what goes without the reply being written
  - [Drafts (`lib/drafts.dart`, `app/drafts.rs`)](docs/design/composing.md#drafts-libdraftsdart-appdraftsrs): each chat its own, while the app runs
- [The message view (`views/message.rs`, `engine/message_actions.rs`, `rich.rs`, `media::kind`, `lib/message_view.dart`)](docs/design/message-view.md) (cited as "The message view")
- [Forwarding a message to other chats (`forward.rs`, `engine/forward.rs`, `client/forward.rs`, `app/forward.rs`, `lib/forward.dart`)](docs/design/forwarding.md): what goes with it, and that nothing says where it came from
- [Scheduled messages (`scheduled.rs`, `client/scheduled.rs`)](docs/design/scheduled-messages.md): sent at their time by the device they were written on, once, and not when they're over an hour late
- [Unsent messages kept across restarts (`outbox::Saved`, `Store::put_send`)](docs/design/sending-files.md#kept-across-restarts-outboxsaved-storeput_send)
- [Notification replies and thread replies through the outbox (`send_outcome`, `start_in_thread`)](docs/design/sending-files.md#notification-replies-and-threads)
- [Pasting pictures (`app/paste.rs`, `lib/paste.dart`, `ClipboardPictures.kt`)](docs/design/sending-files.md#pasting-pictures-apppasters-libpastedart-clipboardpictureskt)
- [Recording voice messages (`voice_note.rs`, `start_recorded_voice`, `app/voice_rec.rs`)](docs/design/voice-recording.md) (cited as "Recording voice messages"): the phone's format from the desktop's composer, on Linux and Windows through core's encoder (`voice_m4a.rs`); a made-up recorder for the demo and tests
- [Playing voice messages (`voice_play.rs`, `voice_m4a::probe`, `app/voice.rs`, `sound.rs`)](docs/design/voice-playing.md) (cited as "Playing voice messages"): core's length on every desktop, and core's WAV for Linux's and Windows' players; caps for what's received
- [Several files at once (`staging.rs`, `client/staging.rs`, `lib/staging.dart`)](docs/design/sending-files.md#several-files-at-once-stagingrs-clientstagingrs-libstagingdart) (cited as "Sending files: Several files at once")
- [Debug log (`crates/guild-log`, `lib/debug_log.dart`, `app/debug_log.rs`)](docs/design/debug-log.md) (cited as "Debug log")
  - [Shake to open (`lib/shake.dart`, `Shake.kt`, `AppDelegate.swift`)](docs/design/debug-log.md#shake-to-open-libshakedart-shakekt-appdelegateswift): the phone's shake, and Help → Debug Log on the desktop
- [Image viewer (`lib/image_viewer.dart`, `lib/emoji_info.dart`, `app/viewer.rs`)](docs/design/image-viewer.md) (cited as "Image viewer")
- [A chat's photos, files and links (`chat_media.rs`, `store/media_index.rs`, `app/chat_media.rs`, `lib/chat_media.dart`)](docs/design/chat-media.md): the lists, the store's index of them, and an old store getting one
- [Sending a contact card (`share_contact.rs`, `app/share_contact.rs`, `lib/share_contact.dart`, `ContactPicker.kt`, `ContactPicker.swift`)](docs/design/contact-cards.md): whom the list offers, why nothing is ticked, the system's pickers without a permission, sharing a Signal account
- [Storage, automatic downloads and photo quality (`data_settings.rs`, `auto_download.rs`, `photo_quality.rs`, `storage_use.rs`, `app/data_storage.rs`, `lib/data_storage.dart`)](docs/design/storage-and-downloads.md): which files come unasked on which connection, how big our photos go, what takes the room and deleting it here, Signal's chat limits
- [View-once media (`engine/view_once.rs`, `client/view_once.rs`, guild-presage `view_once.rs`, `lib/view_once.dart`, `app/view_once.rs`)](docs/design/view-once.md) (cited as "View-once media")
- [Videos and GIFs (`crates/guild-core-signal/src/media.rs`, `client/play.rs`, `apps/desktop/src/player.rs`, `app/playback.rs`, `lib/player.dart`, `Player.kt`, `Player.swift`)](docs/design/videos-and-gifs.md) (cited as "Videos and GIFs")
  - [Videos on Linux and Windows (`guild_core::video_play`, `player/soft.rs`, `sound/stream.rs`)](docs/design/desktop-video.md) (cited as "Videos on Linux and Windows"): core's own player, H.264 and HEVC in Rust, the limits on a received file
- [Link cards (guild-presage `link_cards.rs`, `client/edits.rs`, presage's `previews.rs`)](docs/design/link-cards.md) (cited as "Link cards")
- [Viewed receipts (`engine/viewed.rs`, `client/viewed.rs`, guild-presage `viewed.rs`, guild-ffi `viewed.rs`, `lib/viewed.dart`, `app/viewed.rs`)](docs/design/viewed-receipts.md) (cited as "Viewed receipts")
- [Slow networks (`cdn.rs`, `client/fetch_later.rs`, guild-presage `cdn.rs` and `pack_list.rs`, guild-ffi `lanes.rs`, `lib/lanes.dart`, `lib/unreachable.dart`)](docs/design/slow-networks.md) (cited as "Slow networks")
- [Staying connected (guild-presage `download.rs` and `reconnect.rs`)](docs/design/staying-connected.md) (cited as "Staying connected")
- [Recent emoji and quick reactions (`emoji_use.rs`, `client/emoji_use.rs`, guild-ffi `emoji_use.rs`, `app/emoji_use.rs`, `lib/emoji_use.dart`)](docs/design/recent-emoji.md) (cited as "Recent emoji and quick reactions")
- [Emoji picker search (`emoji/search.rs`, guild-ffi `emoji_search.rs`, `app/emoji_search.rs`, `lib/emoji.dart`)](docs/design/emoji-search.md)
- [The expression panel (`picker.rs`, `client/picker.rs`, guild-ffi `picker.rs`, `lib/expressions.dart`, `lib/section_scroll.dart`, `lib/panel_dock.dart`, `lib/sticker_suggest.dart`)](docs/design/expression-panel.md) (cited as "The expression panel")
- [Stickers (`client/stickers.rs`, `sticker_art.rs`, `views/sticker_pack.rs`, `app/stickers.rs`, `lib/sticker_panel.dart`, `lib/sticker_pack.dart`, `lib/sticker_hold.dart`)](docs/design/stickers.md) (cited as "Stickers")
- [Making sticker packs (`sticker_maker/`, `client/sticker_maker.rs`, guild-ffi `sticker_maker.rs`, `app/sticker_maker.rs`, `lib/sticker_maker.dart`; Remove background's model in `assets/cutout/`)](docs/design/sticker-maker.md) (cited as "Making sticker packs")
- [What official Signal sends (`special.rs`, guild-presage `mapping/special.rs`, `app/special.rs`, `lib/special.dart`)](docs/design/signal-only-content.md) (cited as "What official Signal sends")
- [Stories (`stories.rs`, `engine/stories.rs`, `client/stories.rs`, guild-presage `stories.rs` and `mapping/stories.rs`, guild-ffi `stories.rs`, `app/stories/`, `lib/stories/`)](docs/design/stories.md) (cited as "Stories")
- [Groups in common (`engine/in_common.rs`, `client/in_common.rs`, guild-ffi `in_common.rs`, `app/in_common.rs`, `lib/in_common.dart`)](docs/design/groups-in-common.md) (cited as "Groups in common")
- [Reporting (`report.rs`, `client/reports.rs`, `client/report_spam.rs`, guild-presage `report_spam.rs` and `spam_token.rs`, guild-ffi `reports.rs`, `app/reports.rs`, `lib/reports.dart`)](docs/design/reporting.md) (cited as "Reporting")
- [Developer Mode (`engine/copy_ids.rs`, `client/copy_ids.rs`, guild-ffi `copy_ids.rs`, `app/copy_ids.rs`, `lib/copy_ids.dart`)](docs/design/developer-mode.md) (cited as "Developer Mode"): Copy … ID in every menu, from one list in core
- [Core is eight crates (`crates/guild-core*`)](docs/design/core-crates.md): what each is for, where a new module goes, how its tests are laid out
- [Shared logic: core decides, the apps draw (guild-ffi `pure.rs`, `lib/pure.dart`, `tests/vectors/`, guild-ffi `tests/dart_logic.rs`)](docs/design/shared-logic.md) (cited as "Shared logic")
- [One update at a time (`apps/desktop/src/app.rs`, `app/clicks_ui_tests.rs`)](docs/design/desktop-structure.md) (cited as "One update at a time"): never read the desktop app's handle inside its own update
- [Plain Signal groups (`plain_group.rs`, `client/plain_group.rs`, guild-ffi `plain_group.rs`, `app/plain_group.rs`, `lib/plain_group.dart`)](docs/design/plain-groups.md) (cited as "Plain Signal groups"): their settings as Signal's apps have them
  - [Starting one (`new_group.rs`, `client/new_group.rs`, guild-presage `new_group.rs`, `app/new_group.rs`, `lib/new_group.dart`)](docs/design/plain-groups.md#starting-one-new_grouprs-clientnew_grouprs-guild-presage-new_grouprs-appnew_grouprs-libnew_groupdart): New Group, and introducing two people
  - [A person's menu (`person_menu.rs`, `app/moderation.rs`, `lib/person_menu.dart`)](docs/design/plain-groups.md#a-persons-menu-person_menurs-appmoderationrs-libperson_menudart): who sees which rows, and Invite to Server
  - [Built-in slash commands (`slash_builtin.rs`, `client/slash_builtin.rs`)](docs/design/plain-groups.md#built-in-slash-commands-slash_builtinrs-clientslash_builtinrs): Discord's own, where sigcord can do them
- [Announcement-only groups (`engine/announce_only.rs`, `client/send_rules.rs`, guild-presage `stored_group.rs`, `third_party/presage`, guild-signalcli `revisions.rs`)](docs/design/announcement-only.md) (cited as "Announcement-only groups"): Signal's "Only admins can send", kept from the group's state on both backends, and a non-admin's posts dropped on arrival as Signal-Android drops them
- [Our camera and screen on a desktop (`guild_core::capture`, `webcam.rs`, `screen_share.rs`, `app/own_video.rs`)](docs/design/desktop-capture.md): AVFoundation, V4L2 and Media Foundation; macOS's own picker, the desktop's portal and X11 for the screen; one open camera for the call and the check, what's said when there's no picture, and the stand-in devices the tests use
- [Desktop on Linux and Windows (`places.rs`, `sound.rs`, `dock.rs`, `guild_core::desktop_os`, `./dev linux`, `./dev windows`, `third_party/gpui-pre-windows`, `third_party/gpui-pre-linux`)](docs/design/desktop-platforms.md): what differs from the Mac and where, what's missing and how it's said, building on the server, ending under Wine, packaging and updates
- [The Mac App Store's build (`flavour.rs`, `scripts/mac-store.sh`, `installed.rs`, `updates/none.rs`)](docs/design/mac-store.md): what a store's build leaves out, Apple's sandbox and what it stops, GPUI's private API, moving to it from the Mac app we hand out
- [Calls on Windows (`scripts/windows-msvc.sh`, `screen_share/windows_screens.rs`)](docs/design/windows-calls.md): why the Windows build moved from MinGW to Microsoft's target, what else was tried, SQLCipher's OpenSSL beside WebRTC's BoringSSL, licences, size, crash logs
- [Zoom on a computer (`guild_core::zoom`, `apps/desktop/src/zoom.rs`, `app/narrow.rs`, `third_party/gpui-pre`)](docs/design/zoom.md): ⌘+, ⌘− and ⌘0 for the whole app, how our GPUI draws it, what gives way in a narrow window, why the phones have none
- [The demo in a browser (`apps/desktop/src/web.rs`, `crates/web-*`, `scripts/web.py`, `./dev web`)](docs/design/web.md): the desktop app compiled to wasm as static files, why not Flutter's, the crates that stand in for std, tokio and the ciphers there, what's missing and how it's said, the page round it, what lasting storage would take
- [Tried in the running app (`real_input.rs`, `app/nav_probe.rs`, `apps/desktop/sound-sink.sh`, shots 91 to 96)](docs/design/desktop-tries.md): real keys, clicks, pastes and sound on each desktop, and what they found
- [Build caches and the disk (`scripts/disk.py`, `scripts/gate.py`, `scripts/worktree.sh`)](docs/design/build-disk.md): `./dev disk`, the sweep, the gate's budget
- [The tests on GitHub (`scripts/ci.py`, `scripts/public.py`, `scripts/public-allow.toml`, `.github/workflows/tests.yml`, `./dev ci`)](docs/design/ci.md): what's looked for before a branch goes public for its run, and what a run may do
- [Screen readers (`spoken.rs`, guild-ffi `spoken.rs`, `says.rs`, `popup.rs`, `app/by_keyboard.rs`, `app/news.rs`, `lib/screen_reader.dart`)](docs/design/screen-readers.md): core's words for what's read, what the phones and the desktop do with them, the desktop without a mouse, what GPUI can't tell macOS, the tests that walk every screen, what only a person can judge
- [Limits](docs/design/overview.md#limits)
