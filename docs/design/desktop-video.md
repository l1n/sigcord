## Videos on Linux and Windows (`guild_core::video_play`, `player/soft.rs`, `sound/stream.rs`)

Videos and GIFs play inside the desktop app on Linux and Windows as on the
Mac: the same views and controls (`app/playback.rs`), the same rules for
the end, looping and the size decoded at (`video_play.rs`, which the Mac's
player asks too). Only the player under them differs. The Mac's is
AVFoundation; here it's core's own, the same code on both.

## Why our own, in Rust

What a player for these two had to be, and what each choice came to
(December 2026):

- **It has to be there.** Ubuntu's desktop, 24.04 and 26.04 alike, comes
  with GStreamer and no H.264 decoder at all (its installer's package list:
  no gst-libav, no openh264, no libavcodec), so a player that asks the
  system would play nothing Signal sends on the commonest Linux desktop
  until its owner installed one. Windows' N editions come without Media
  Foundation.
- **The file is someone else's.** GStreamer, FFmpeg and OpenH264 are C or
  C++, and a flaw in one is a stranger writing in the memory that holds the
  account's keys (browsers run them in a sandbox; we have none). A flaw in
  a Rust decoder is, nearly always, a video that doesn't play: the two we
  use keep `unsafe` to their vector kernels and to sharing pictures between
  threads.
- **It has to be tried.** The Windows build is only ever run here under
  Wine, whose Media Foundation is Wine's own over GStreamer: a pass there
  says little of Windows'. Core's player does the same work on every
  system, so what passes on Linux and under Wine, and in core's tests on
  the Mac, is what Windows runs too.
- **It has to fit and to link.** The Windows build was MinGW's then, so a library
  built for Microsoft's compiler won't link, and Linux's package has to
  stay under Signal's 100 MiB. The two decoders are plain crates, with no
  C and no dependencies, and add 2 MB to the program, about half a megabyte
  zipped.

So: MPEG-4 is read by us (`mp4.rs`), H.264 decoded by `rust_h264` and HEVC
by `rust_h265` (both MIT or Apache-2.0), AAC by `ruaac` as voice messages'
is. On the streams we made to compare (x264 and x265: baseline, main and
high, several slices, interlaced, 4K, 10 bits) both gave FFmpeg's pictures
to the byte.

What that costs: the processor does all of it, where the Mac's and
Windows' own players use the graphics chip. Pictures of 720p and up are
decoded several at once (up to eight threads). On the build server (16
threads of a 2.45 GHz EPYC, with other work on it) 1080p at 30 a second
plays with every frame in its place, H.264 and HEVC alike, and 4K HEVC with
nine in ten; 4K H.264 shows 7 to 22 of its 30. A player that falls behind
leaves out frames no other is made from, then goes on from the next one it
can start at, and never lets the sound go.

Not chosen: OpenH264 (C++, no HEVC; tried through its crate it failed on
our streams with B-frames, and without nasm to build its assembly it's no
faster than Rust), dav1d (AV1, which Signal's apps don't send).
Media Foundation remains the way to play what core doesn't on Windows, and
GStreamer on Linux, if it's ever asked for: a second source of frames
behind the same `Reel`.

## What plays

H.264 and HEVC (8 and 10 bits) with AAC-LC in MP4, QuickTime, M4V and 3GP,
whole or in fragments, turned upright, trimmed as the file's edit list
says. That's what Signal's apps and phones' cameras make. HDR shows without
tone mapping, so paler than on a Mac.

Not WebM, VP9, AV1, or the formats of old cameras: the file's card says
which it is ("This video is VP9, which doesn't play here.") with a button
that opens it in the system's player, as the viewer has. The Mac's player
takes no WebM either. A video whose sound is in another format (Opus,
AC-3, HE-AAC, whose patents run into 2027) plays silently, and the mute
button says why. The words are core's (`Why`, `no_sound`).

## A received file is untrusted

Before anything is decoded: the file is at most 100 MB (Signal's own
limit), its index 32 MB, its length two hours, its picture 4096×2304 pixels
in all and 8192 on a side, and the pictures a stream may have the decoder
keep 256 MB. The index is checked, and so is every parameter set in the
stream as it comes, since those are what the decoder sizes its memory by.
Every count and offset in the index is checked against the file. A file cut
short plays as far as it goes; a damaged frame is passed over. A panic in a
decoder is caught on the player's thread, and is a video that can't play.
`cargo fuzz`'s `video_play` target puts whole files through all of it.

## How it plays (`player.rs`)

A thread a video reads and decodes, three pictures and half a second of
sound ahead. Each picture is shrunk to the size it's drawn at and turned to
BGRA there (`picture.rs`), so the UI thread only takes the newest whose
time has come and hands it to GPUI, which draws it as an image: its
`surface()` takes only a Mac's buffers. A GIF opens no sound output.

The sound is the clock. cpal (which already records voice messages) opens
the default output, ALSA's on Linux, which PipeWire and PulseAudio serve,
and WASAPI's on Windows; each time it asks for samples it says when they'll
be heard, and the picture follows that. With no sound, no output, or one
that stops asking (headphones unplugged), it's the computer's clock.

## Tests

The test videos (`assets/test/make-colours.sh`) have a colour a second and
a tone in every other, so a test can say what must be on screen, and heard,
at a time. Core's run the player on a clock they move themselves:
nothing waits for real time or depends on the machine's speed. Shots 96
(`./dev shots`, `./dev linux shots`, `./dev windows shots`) play the same
video in the app, as a GIF and in the viewer, with real clicks and keys,
compare the pixels drawn with where the player says it is, and record the
sound.
