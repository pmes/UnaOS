#!/bin/bash
# THUMB-REMAKE-COST (SR1593) fixtures: every file made here by ffmpeg's own generators (lavfi), nothing fetched, nothing
# from a person. Pictures: a mandelbrot field with film grain (detail and noise, so a file is a phone photo's size).
# Films: the same field moving, with grain. Sounds: pink noise under a tone. RAW is made by the test (raw_core::synth).
set -e
O=$1; cd "$O"; F="ffmpeg -hide_banner -loglevel error -y -threads 2"
pic() { $F -f lavfi -i "mandelbrot=s=$1:start_scale=$4:end_scale=0.0001,noise=alls=$5:allf=t,format=$6" -frames:v 1 $7 "$2.$3"; }
pic 4032x3024 jpg-12mp jpg 0.9 9 yuvj420p "-q:v 3"
$F -f lavfi -i "mandelbrot=s=4032x3024:start_scale=0.8:end_scale=0.0001,scale=8064:6048,noise=alls=9:allf=t,format=yuvj420p" -frames:v 1 -q:v 3 jpg-48mp.jpg
pic 1170x2532 png-screenshot png 0.9 0 rgb24 ""
pic 3000x2000 png-6mp-photo png 0.7 6 rgb24 ""
M="mandelbrot=s=1920x1080:rate=30,noise=alls=6:allf=t,format=yuv420p"
M4="mandelbrot=s=3840x2160:rate=30,noise=alls=6:allf=t,format=yuv420p"
$F -f lavfi -i "$M" -t 20 -c:v libx264 -preset ultrafast -b:v 12M film-h264-1080p-moov-end.mp4
$F -i film-h264-1080p-moov-end.mp4 -c copy -movflags +faststart film-h264-1080p-faststart.mp4
$F -i film-h264-1080p-moov-end.mp4 -c copy film-h264-1080p.mkv
$F -f lavfi -i "$M" -t 5 -c:v libvpx-vp9 -deadline realtime -cpu-used 8 -b:v 8M film-vp9-1080p.webm
$F -f lavfi -i "$M4" -t 4 -c:v libx264 -preset ultrafast -b:v 45M film-h264-4k-phone.mp4
$F -f lavfi -i "$M4" -t 2 -c:v libx265 -preset ultrafast -x265-params log-level=error:pools=2 -tag:v hvc1 -b:v 25M film-hevc-4k-phone.mp4
$F -f lavfi -i "$M" -t 2 -c:v libsvtav1 -preset 12 -b:v 6M film-av1-1080p.mp4 2>/dev/null
S="anoisesrc=color=pink:amplitude=0.3:sample_rate=44100[n];sine=f=440:r=44100[s];[n][s]amix=2,pan=stereo|c0=c0|c1=c0"
snd() { $F -filter_complex "$S" -t $1 $3 "$2"; }
snd 240 sound-4min.mp3 "-c:a libmp3lame -b:a 192k"
snd 240 sound-4min.flac "-c:a flac"
snd 240 sound-4min.opus "-c:a libopus -b:a 128k"
snd 240 sound-4min.m4a "-c:a aac -b:a 192k"
snd 600 sound-10min.wav ""
for i in $(seq 1 4000); do echo "Line $i of a plain text a person wrote, long enough to wrap once or twice."; done > text-300kb.txt
ls -la
