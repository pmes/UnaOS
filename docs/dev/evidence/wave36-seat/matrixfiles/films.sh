cd /root/unaos-bench/scratch/cloud/wave36/matrixfiles/films
g(){ nice ffmpeg -loglevel error -y -f lavfi -i "$1" "${@:2}"; }
N="noise=alls=10:allf=t"
g "testsrc2=s=1920x1080:r=30:d=2,$N" -c:v libx264 -preset veryfast -pix_fmt yuv420p -bf 2 -g 60 h264_1080.mp4
g "testsrc2=s=1920x1080:r=30:d=2,$N" -c:v libx265 -preset ultrafast -x265-params log-level=error -pix_fmt yuv420p -tag:v hvc1 -g 30 hevc_1080.mp4
g "testsrc2=s=3840x2160:r=30:d=1,$N" -c:v libx265 -preset ultrafast -x265-params log-level=error -pix_fmt yuv420p -tag:v hvc1 -g 30 hevc_4k.mp4
g "testsrc2=s=1920x1080:r=30:d=3" -c:v libvpx-vp9 -deadline realtime -cpu-used 8 -g 60 -b:v 4M vp9_1080.webm
g "testsrc2=s=1920x1080:r=30:d=2" -c:v libsvtav1 -preset 12 -g 60 av1_1080.mp4 2>/dev/null
ls -la
