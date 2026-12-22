#!/bin/bash
# AVIF-SPEED (SR1703): the ten streams of unaos/libs/media/av1_core/tests/fixtures/speed, by ffmpeg's own generators and encoders, nothing
# fetched. $1 = a folder that holds heic/scene.png (thumbheic/make-heic.sh). Another build of the encoders writes other bytes: the digests in
# tests/speed_pins.rs belong to the committed files.
set -e
cd "$1"; F="ffmpeg -hide_banner -loglevel error -y"; AOM="-c:v libaom-av1 -cpu-used 6 -threads 2"; Z="zoompan=z='1+0.01*on':d=1:s=352x288"
mk() { n=$1; vf=$2; fr=$3; shift 3; $F -loop 1 -i heic/scene.png -vf "$vf" -frames:v $fr "$@" -f ivf $n.ivf; }
mk still12 "scale=354:211,format=yuv444p12le" 1 $AOM -crf 25
mk lossless "scale=98:66,format=yuv444p" 1 $AOM -crf 0 -aom-params lossless=1
mk mono "scale=354:211,format=gray" 1 $AOM -crf 30
mk lowq "scale=705:523,format=yuv420p" 1 $AOM -crf 60
mk qm "scale=354:211,format=yuv420p" 3 $AOM -crf 40 -aom-params enable-qm=1
mk move10 "$Z,format=yuv420p10le" 16 $AOM -crf 45
mk grain "$Z,format=yuv420p" 8 $AOM -crf 40 -aom-params film-grain-test=2
mk svtmove "$Z,format=yuv420p" 24 -c:v libsvtav1 -preset 8 -crf 35
mk superres "scale=704:522,format=yuv420p" 3 -c:v libsvtav1 -preset 8 -crf 40 -svtav1-params superres-mode=1:superres-denom=13:superres-kf-denom=13
$F -f lavfi -i "testsrc2=s=352x288:d=1:r=12" -pix_fmt yuv420p $AOM -crf 30 -aom-params tune-content=screen -f ivf screen.ivf
