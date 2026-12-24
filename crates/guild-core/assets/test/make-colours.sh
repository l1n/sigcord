#!/usr/bin/env bash
# Makes the player's test videos (src/video_play/tests.rs), so what's on
# screen can be told by its colour at a time:
#   colours.mp4       red, green, blue, white, a second each (320×180, 30 a
#                     second, H.264 with B-frames, a sync frame a second);
#                     a tone (AAC, 440 Hz, quiet) in the green and the white
#   colours-hevc.mp4  the same picture in HEVC, 10 bits a sample, no sound
#   colours-frag.mp4  colours.mp4 written in fragments, as a browser or a
#                     screen recorder does
# Checked in, so builds and tests need no encoder. Needs ffmpeg with x264
# and x265: ./make-colours.sh, in this folder.
set -euo pipefail
cd "$(dirname "$0")"
ff=(ffmpeg -nostdin -hide_banner -v error -y)
part() { echo "color=c=$1:s=320x180:r=30:d=1,format=yuv420p[$2]"; }
picture="$(part 0xff0000 a);$(part 0x00ff00 b);$(part 0x0000ff c);$(part 0xffffff d);[a][b][c][d]concat=n=4,setparams=colorspace=smpte170m:range=tv[v]"
tone="sine=f=440:r=48000:d=4,volume='if(mod(floor(t),2),0.5,0)':eval=frame,aformat=channel_layouts=stereo[s]"
"${ff[@]}" -filter_complex "$picture;$tone" -map '[v]' -map '[s]' -c:v libx264 -profile:v main -preset slow -crf 20 -g 30 -bf 2 \
  -c:a aac -b:a 48k -fflags +bitexact -flags +bitexact -movflags +faststart colours.mp4
"${ff[@]}" -filter_complex "$picture" -map '[v]' -c:v libx265 -x265-params log-level=0:keyint=30:min-keyint=30:bframes=3:open-gop=1 \
  -pix_fmt yuv420p10le -crf 20 -tag:v hvc1 -fflags +bitexact -flags +bitexact -movflags +faststart colours-hevc.mp4
"${ff[@]}" -i colours.mp4 -c copy -fflags +bitexact -movflags +frag_keyframe+empty_moov+default_base_moof colours-frag.mp4
