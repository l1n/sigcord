# Playing voice messages (`voice_play.rs`, `voice_m4a::probe`, `app/voice.rs`, `sound.rs`)

A voice message plays in the chat on every desktop, with its length, a
progress line, Play and Pause, as on the phone. GPUI has no audio, so each
desktop plays through a player of its system's; what's the same everywhere
is in core (`guild_core::voice_play`), so every desktop shows the same
length for the same file and plays the same files itself.

## What arrives

Signal's attachments carry no length (see Recording voice messages), so
each app reads it from the file. What arrives depends on who sent it:

- **AAC in MPEG-4** (`.m4a`): ours, from every app, and Signal's iPhone
  app's.
- **AAC in ADTS frames**: Signal-Android's (its recorder's `AAC_ADTS`),
  sent as `audio/aac` too.
- **MP3**: Signal Desktop's.

Core reads the first two (`voice_m4a`: ruaac's AAC-LC decoder, our own
reading of MPEG-4's index and of ADTS's frame headers), not MP3.

## The length: core's, on every desktop

`voice_play::length` reads it from the index without decoding: the edit
list or iTunes' gapless tag (`iTunSMPB`) in MPEG-4, which is exactly what
decoding gives; the frames in ADTS, which records no priming, so it's up to
a frame or two (about 50 ms) longer than what was said.

The Mac read every length with `afinfo` before. On MPEG-4 the two agree to
the millisecond (`afinfo_and_core_agree_where_afinfo_reads_lengths`), but
on ADTS `afinfo` only estimates from the bit rate of what it samples: 9.4 s
for a 3 s message. So core's is the length on every desktop, and a Mac's
`afinfo` reads only what core doesn't: MP3, WAV, AIFF, CAF and FLAC. Linux
and Windows have nothing for those, so they show no length (`–:––`).

## How it plays (`voice_play::route`)

- **Mac**: the file itself, through `afplay`, which reads everything above.
- **Linux and Windows**, what core reads: core decodes it to a 16-bit WAV
  (`to_wav`, off the UI thread; an hour takes about a second), which plays
  through `pw-play`, `paplay` or `aplay` on Linux, and through our own
  player on Windows (`sound/wave_out.rs`: winmm's waveOut, a quarter second
  at a time from a thread of its own). Windows has no player program, and
  PlaySound, which plays sound effects, can't pause and plays one sound at a
  time for the whole app. The WAV goes when it stops; ones a crash left are
  swept once they're older than anything can play for.
- **Linux**, what core doesn't read: the file goes to the player program as
  it is (PipeWire's and PulseAudio's read what libsndfile reads: FLAC, Ogg,
  and MP3 from libsndfile 1.1). `aplay` reads only WAV and plays anything
  else as noise, so there it opens in the system's player.
- **Windows**, what core doesn't read: the system's player.

Pause stops the player program where it is (`SIGSTOP`, then `SIGCONT`), or
pauses waveOut. A file that won't play here (core can't decode it, the
player program stops at once, Windows has no output for it) opens in the
system's player, with core's words (`PLAYS_ELSEWHERE`). The voice
recording's review plays the same ways.

## A received file is untrusted

Core reads none larger than Signal's limit for an attachment (100 MB,
`MOST_BYTES`), and checks the index against two hours (`MOST_MS`) before
decoding or allocating anything for it, so a hostile index can't ask for
the machine's memory or an afternoon of decoding. Its tables are read in
one pass each. Reading the length and decoding run off the UI thread.

## Tests

Core's tests cover the length against decoding for each kind of file, the
caps, the routes, the clock and the WAV. The desktop's GPUI tests stand in
each system (`voice::AS_IF`), so every machine runs the Linux, Windows and
Mac ways: length, play, pause, resume, the end, a file core can't decode,
one Windows can't play, and pressing again. Nothing plays out loud there
(`sounds: false`): the clock runs alone. Windows' player has its own test
under Wine (`./dev windows test`): it plays to ALSA's null device there,
pauses, resumes, ends and stops (or says there's no output, where none).
