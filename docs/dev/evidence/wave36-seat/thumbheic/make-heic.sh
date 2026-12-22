#!/bin/bash
# THUMB-HEIC (SR1680): the parts of a phone-shaped photo, by ffmpeg's own generator and libx265, nothing fetched: 48 HEVC
# pictures of 512 x 512 and one of 320 x 240 (heic/), and an AVIF of the same scene. handlers/matrix/tests/remake_cost.rs
# puts the two .heic files together with demux_core's writer. NOT a phone's file: what one writes is not known here.
set -e
mkdir -p "$1/heic"; cd "$1"; F="ffmpeg -hide_banner -loglevel error -y -threads 2"
SCENE="mandelbrot=s=4032x3024:start_scale=0.9:end_scale=0.0001,noise=alls=5:allf=t,format=yuv420p"
X="-frames:v 1 -c:v libx265 -preset medium -crf 24 -x265-params log-level=error:pools=2:keyint=1 -f hevc"
$F -f lavfi -i "$SCENE" -frames:v 1 heic/scene.png
for i in $(seq 0 47); do $F -i heic/scene.png -vf "pad=4096:3072:0:0,crop=512:512:$((i % 8 * 512)):$((i / 8 * 512)),format=yuv420p" $X "$(printf heic/t%02d.hevc $i)"; done
$F -i heic/scene.png -vf "scale=320:240:flags=area,format=yuv420p" $X heic/thmb.hevc
$F -i heic/scene.png -frames:v 1 -vf format=yuv420p -c:v libsvtav1 -preset 10 -crf 30 -svtav1-params avif=1 photo-12mp.avif 2>/dev/null || $F -i heic/scene.png -frames:v 1 -vf format=yuv420p -c:v libaom-av1 -still-picture 1 -cpu-used 8 -crf 30 photo-12mp.avif
ls -la heic | head -8; ls -la
