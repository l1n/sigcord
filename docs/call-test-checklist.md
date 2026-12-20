# Call test checklist (phone)

These calls test the phone's call features against a real call. Signal can't
call your own account, so you need one other person (a friend on the official
Signal app is fine) or a second phone with its own account. Run them on the
build installed 2026-12-14 19:01. For each item, note **pass** or what went
wrong, and roughly when, so I can find it in the logs.

Calls go through Signal's relays like any Signal call. Nothing here posts to
servers or groups you don't already use, apart from the call itself and the
test group in step 3.

## 1. One-to-one calls (rows: 1:1 calls, screen share)

1. In your chat with the other person, tap the phone button. Their phone
   rings. They answer, and you both hear each other.
2. Mute on your side: they see you muted and can't hear you. Unmute.
3. They mute: your call screen shows them muted.
4. Hang up from your side. Call again and let them hang up. Both ends close.
5. They call you. Your phone rings with Accept / Decline. Decline: their side
   ends. They call again; Accept works.
6. Video call: turn your camera on and off. They see you, and you see them
   when they turn theirs on.
7. Share Screen (Android asks for screen-recording permission first). They
   see your screen. Stop sharing, and your camera or face comes back.

## 2. Group calls (rows: group calls, who's speaking, soundboard)

Make a small plain Signal group with just the two of you (from either app),
called something like "call test".

1. Start a call from the group's header on your phone. They join from their
   app. You both hear each other.
2. Who's speaking: while they talk, a green ring shows round their tile, and
   it goes away about half a second after they stop.
3. Reactions: send 👍 from the reaction bar. It floats up on your side, and
   they see it on theirs.
4. Soundboard: React → pick a sound. You hear it (our apps play it); they see
   its emoji.
5. Video and Share Screen work in the group call as in step 1. Your shared
   screen shows big for them.
6. Leave. They're still in, and the group shows the call as ongoing with Join.
   Join again.

## 3. Ringing (row: ringing a group's members)

1. In the test group, start a call with **Ring members** on. Their phone
   rings like any Signal group call. They decline, and your side notes it.
2. Ring again; they join from the ring.
3. They start a ringing call in the group. Your phone shows the full-screen
   ring with Join / Decline. Try both.

## 4. Voice and stage channels (rows: voice, video and stage channels; persistent voice channels)

This needs a server you run that they're a member of. If you don't want to
invite them to one, skip this section and say so.

1. Tap a voice channel. The sheet shows who's there and Join Voice. Join.
2. They join the same channel's call from their app (to them it's a group
   call). They're listed under the channel on your phone.
3. Stage channel, if you made one: they join as a listener and can't unmute
   from our app (on the official app they're asked to mute). Invite them to
   speak, then move them back to the audience. End the stage.

## 5. Call links (row: call links)

1. Home → Call links → create one. Copy it and send it to them. You both
   join and hear each other. The call shows the link's name.
2. They make a call link in their app and send it. Tapping it in our chat
   opens the sheet, and Join works.

## What to send back

The section and step numbers that failed, what you saw, and the times. If
you're happy for me to, I'll read our app's own log lines from those times
through the tunnel (filtered to our app; never the LAN adb). Then I'll fix
what broke and send a new APK. Passing sections move from ◐ to ✅ in the feature matrix.

iPhone: the same steps confirm the iOS side once the app is installed from
Xcode. Screen share there opens iOS's broadcast sheet; it needs the App Group
`group.app.sigcord` registered for the team first.
