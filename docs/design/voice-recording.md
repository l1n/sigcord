# Recording voice messages (`voice_note.rs`, `start_recorded_voice`, `app/voice_rec.rs`)

The phone records voice messages and the desktop only played them. Signal
Desktop and Discord both record on a computer, so the desktop does too,
and what it sends is the phone's message: official Signal shows either as
a voice message, not a file.

## What goes on the wire

As the phone and Signal's iPhone app send them: AAC in an MPEG-4 file
(`voice-message.m4a`), 44.1 kHz mono at 64 kbit/s, content type
`audio/aac` (what core's `sent_type` gives `.m4a`, and what Signal-Android
sends), and the attachment's `VOICE_MESSAGE` flag (`AttachmentSpec`'s
`voice_note`). Signal's attachments carry no duration or waveform: each
app reads them from the file. Signal Desktop itself sends MP3; every Signal
app plays both.

These numbers are in core (`guild_core::voice_note`) once, so the desktop's
recorder and the demo's use the same, and a change to the phone's is a
change here.

Where the system has no encoder that makes that file, core makes it
(`guild_core::voice_m4a`): Linux and Windows record into it, and so does
the demo's made-up voice there. AAC-LC comes from ruaac (pure Rust, MIT,
no dependencies; fdk-aac's licence doesn't suit ours); the MPEG-4 file is
written by core: its index first, as Apple's recorders write it, and the
encoder's 1024 samples of priming trimmed twice over, by an edit list
(ExoPlayer, Chromium, AVFoundation) and by iTunes' `iTunSMPB` tag (Apple's
AudioFile, which takes no edit list and otherwise assumes its own encoder's
2112), so every player hears what was recorded and no more. A microphone at
another rate or with two channels is mixed and resampled in core first (a
windowed sinc, so nothing above 22 kHz folds back). Windows has an AAC
encoder of its own, Media Foundation's, but it makes only 96 to 192 kbit/s;
this one makes the phone's 64, the same on both.

## Core decides, the app draws

`voice_note.rs` holds what isn't drawing:

- **Where.** A voice message is a file, so it goes where files may wait
  (`paste::upload_refusal`: permission, a forum's own composer, a
  timeout). It goes alone, as in Signal Desktop: not while files wait
  above the composer (`ALONE`). Slowmode holds the send, not the
  recording, as it holds files. The phones ask the same rule
  (`voice_refusal`); their microphone was off while slowmode counted
  down. Let go of then, it waits above the box, with core's words for how
  long, and Send is free once it's over.
- **How long.** Under 0.6 s is a slip, not a message (`TOO_SHORT`). An hour
  is the most, as in Signal Desktop: the recording stops there and waits
  in review (`AT_LIMIT`).
- **The draft.** Recording, then review; its length; the clock ("0:07",
  "0:03 / 0:08" while it plays back); the meter (the last 64 levels from
  decibels, -50 dB silent to 0 dB full).
- **Its file.** Each recording gets its own folder, named for the
  attachment (`voice-message.m4a`), so two never share a name and the file
  name sent is the phone's. Queued, it's the outbox's (`queue_send`'s
  temporary files: moved into the data folder, removed once sent); refused,
  it's still the app's, to keep in review.
- **The words**, including the microphone's: where each system turns it
  back on (System Settings on a Mac; Settings › Privacy & security ›
  Microphone on Windows; the sound settings on Linux), and what to say
  when there's none or it's busy (on Linux, which ALSA plugin to install).

`start_recorded_voice` (and `_in_thread`) sends it, for the phones too
(guild-ffi's `send_voice`): in reply to a message, if one is given, and
refused where a file is (a forum's own chat). The phones showed "Replying
to" and sent no reply.

## The desktop

The composer's row has a microphone button after the emoji button, in a
channel's composer (DMs and groups included) and a thread's. Pressed:

1. **Recording.** The bar takes the row's place: Cancel, a red dot, the
   timer, the level meter, Stop, Send. Esc cancels, as in Signal Desktop.
   Send stops and sends in one press.
2. **Review.** Delete, Play (as voice messages received play), a
   progress line, its length, Send. A refused send (a timeout, no
   permission) puts it back here with its reply; slowmode keeps it here.

One recording at a time. It belongs to its chat or thread: leaving stops
it, and its review waits there for when they're back, as text typed there
waits (Signal Desktop stops a recording when its window loses focus, and
keeps it as a draft).

The phone's is held, and letting go sends it. It stops as well when the
hold ends any other way: the system takes the finger away (Home, a call's
screen, the power button), or sigcord isn't in front any more. Nobody let
go then, so it isn't sent: it waits above its chat's box as a file does,
and alone it goes as a voice message. (To Flutter a finger taken away was
as good as let go, and it went to the chat unfinished; and where nobody
says so, it would record on.) Let go before the recorder has started, it's
deleted once it has. (Signal: Android stops at `onPause` and saves a
draft, `VoiceMessageRecordingDelegate.onRecorderCanceled(byUser = false)`;
iOS as the chat goes, `finishRecordingVoiceMessage(sendImmediately: false)`.
Neither sends it.)

A thread's box has the same button, and what's said there goes in the
thread, or waits there. Closing the thread, or a share that puts something
in the box, takes the button from under the finger: that's a hold cut
short too.

A call on an iPhone stops the recorder itself, before sigcord hears of it:
the file is closed, whole, but the recorder's time is 0 then, so the length
is the file's (`AudioChannel.length`; `RunnerTests` in Xcode, which no
`./dev` command runs). Android's never ends that way: it has no longest
length here, and one whose media service died leaves no file to play.

Refused as it's let go of (slowmode, a timeout), it waits there too, with
core's words and the reply it was for, as it's back in review on the
computer. A picked file is asked whether it may wait in the chat; a
recording isn't, being the only copy. It never goes to another chat that was
opened before the recorder had stopped.

As sigcord locks ([App lock](app-lock.md)) it stops as well, and waits: on
the computer the lock says so (`voice_left`), on the phones the lock counts
as not being in front.

**The recorder** is behind a trait (`voice_rec/mic.rs`). On a Mac it's
AVFoundation's `AVAudioRecorder` with core's settings, the recorder Signal's
iPhone app uses: it encodes AAC as it records, and its meter is the level
the bar draws. guild-calls has the microphone too, but through RingRTC's
WebRTC audio device, which is only in the presage build and is a call's,
not a file's. The microphone's permission is AVCaptureDevice's: asked the
first time (the bundle's `NSMicrophoneUsageDescription` says why), and once
refused, core's words say where to turn it on; it never asks again.

On Linux and Windows it's cpal (`voice_rec/device.rs`): ALSA's default
device on Linux, which PipeWire and PulseAudio serve through their ALSA
plugins, and WASAPI's default device on Windows. The audio thread only
hands the samples over; a thread of the recorder's own encodes them with
core's encoder, and the meter is their level each tick. Windows asks
nobody for a desktop app's microphone: its switches in Settings › Privacy
& security › Microphone are either on or off, so the recorder reads them
(the registry's `ConsentStore\microphone` values) and, off, says core's
words where to turn them on, as it does if WASAPI answers "access denied".
Linux has no such switch for an app outside a sandbox; there the words are
for no microphone, and for one the sound server holds (no ALSA plugin).
Reviewing plays as received voice messages do (see Playing voice
messages): on Linux and Windows, whose players read no AAC, core decodes
the recording to a WAV first (an hour takes about a second).

**The demo, screenshots and tests never open the microphone.** Their
recorder makes up a voice (a hum with syllables and breaths, so the meter
moves as for speech) and encodes it as the microphone's would be: with the
Mac's own AAC encoder there (`AVAudioFile`, the same settings), with core's
elsewhere, so what the demo sends is the real format everywhere.
`CallSetup::default()` is that recorder; only a real account's build, or
`SIGNAL_GUILDS_DEMO_MIC=1` on the demo, records the microphone.
