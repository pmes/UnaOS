# STRIAEXPORT-FIT: estimate vs written per choice (release build; the measure behind the design)

Source: export_core tests/fitmeasure.rs `fitmeasure_table` (320x240 textured, or flat; 10 s and 1 s; stereo 48 kHz). "-": `estimate` gives None today.

| choice | picture | length | estimate (B) | written (B) | written vs estimate | files | detail |
|---|---|---|---|---|---|---|---|
| h264 | textured | 10 s | None | 3774545 | - | 2 files | audio.wav=1920044 video.mp4=1854501 |
| crf 23 | textured | 10 s | None | 4856700 | - | 2 files | audio.wav=1920044 video.mp4=2936656 |
| bitrate 400 | textured | 10 s | 2420000 | 2422941 | +0.1% | 2 files | audio.wav=1920044 video.mp4=502897 |
| bitrate 1000 | textured | 10 s | 3170000 | 3170026 | +0.0% | 2 files | audio.wav=1920044 video.mp4=1249982 |
| bitrate 2500 | textured | 10 s | 5045000 | 5036503 | -0.2% | 2 files | audio.wav=1920044 video.mp4=3116459 |
| bitrate 1000 aac | textured | 10 s | 1410000 | 1414432 | +0.3% | 1 files | movie.mp4=1414432 |
| bitrate 1000 aac:96 | textured | 10 s | 1370000 | 1374373 | +0.3% | 1 files | movie.mp4=1374373 |
| bitrate 1000 mp4 | textured | 10 s | 3170000 | 3174128 | +0.1% | 1 files | movie.mp4=3174128 |
| bitrate 1000 none | textured | 10 s | 1250000 | 1249982 | -0.0% | 1 files | video.mp4=1249982 |
| bitrate 1000 hrd | textured | 10 s | 3170000 | 3171086 | +0.0% | 2 files | audio.wav=1920044 video.mp4=1251042 |
| bitrate 1000 two-pass | textured | 10 s | 3170000 | 3172789 | +0.1% | 2 files; stats file 6425 B | audio.wav=1920044 video.mp4=1252745 |
| bitrate 1000 crash-safe | textured | 10 s | 3170000 | 3170322 | +0.0% | 2 files | audio.wav=1920044 video.mp4=1250278 |
| bitrate 1000 mkv | textured | 10 s | 3170000 | 3170554 | +0.0% | 2 files | audio.wav=1920044 video.mkv=1250510 |
| bitrate 1000 bframes 2 | textured | 10 s | 3170000 | 3171184 | +0.0% | 2 files | audio.wav=1920044 video.mp4=1251140 |
| png | textured | 10 s | None | 51253706 | - | 251 files | 000000.png=186734 audio.wav=1920044 |
| i420 | textured | 10 s | None | 30720132 | - | 3 files | audio.wav=1920044 video.i420=28800000 video.json=88 |
| y4m | textured | 10 s | None | 30721674 | - | 3 files | audio.wav=1920044 video.json=87 video.y4m=28801543 |
| raw | textured | 10 s | None | 78720132 | - | 3 files | audio.wav=1920044 video.json=88 video.rgba=76800000 |
| --preset web | textured | 10 s | None | 3214212 | - | 1 files | movie.mp4=3214212 |
| --preset proxy | textured | 10 s | None | 776329 | - | 1 files | movie.mp4=776329 |
| --preset archive | textured | 10 s | None | 51253706 | - | 251 files | 000000.png=186734 audio.wav=1920044 |
| --preset web bitrate 1000 | textured | 10 s | 1410000 | 1415010 | +0.4% | 1 files | movie.mp4=1415010 |
| h264 | textured | 1 s | None | 376767 | - | 2 files | audio.wav=192044 video.mp4=184723 |
| crf 23 | textured | 1 s | None | 484440 | - | 2 files | audio.wav=192044 video.mp4=292396 |
| bitrate 400 | textured | 1 s | 242000 | 240497 | -0.6% | 2 files | audio.wav=192044 video.mp4=48453 |
| bitrate 1000 | textured | 1 s | 317000 | 315680 | -0.4% | 2 files | audio.wav=192044 video.mp4=123636 |
| bitrate 2500 | textured | 1 s | 504500 | 500733 | -0.7% | 2 files | audio.wav=192044 video.mp4=308689 |
| bitrate 1000 aac | textured | 1 s | 141000 | 140781 | -0.2% | 1 files | movie.mp4=140781 |
| bitrate 1000 aac:96 | textured | 1 s | 137000 | 136731 | -0.2% | 1 files | movie.mp4=136731 |
| bitrate 1000 mp4 | textured | 1 s | 317000 | 316406 | -0.2% | 1 files | movie.mp4=316406 |
| bitrate 1000 none | textured | 1 s | 125000 | 123636 | -1.1% | 1 files | video.mp4=123636 |
| bitrate 1000 hrd | textured | 1 s | 317000 | 315983 | -0.3% | 2 files | audio.wav=192044 video.mp4=123939 |
| bitrate 1000 two-pass | textured | 1 s | 317000 | 317857 | +0.3% | 2 files; stats file 675 B | audio.wav=192044 video.mp4=125813 |
| bitrate 1000 crash-safe | textured | 1 s | 317000 | 315742 | -0.4% | 2 files | audio.wav=192044 video.mp4=123698 |
| bitrate 1000 mkv | textured | 1 s | 317000 | 316171 | -0.3% | 2 files | audio.wav=192044 video.mkv=124127 |
| bitrate 1000 bframes 2 | textured | 1 s | 317000 | 331218 | +4.5% | 2 files | audio.wav=192044 video.mp4=139174 |
| --preset web | textured | 1 s | None | 320229 | - | 1 files | movie.mp4=320229 |
| --preset proxy | textured | 1 s | None | 77746 | - | 1 files | movie.mp4=77746 |
| --preset web bitrate 1000 | textured | 1 s | 141000 | 141779 | +0.6% | 1 files | movie.mp4=141779 |
| bitrate 400 | flat | 10 s | 2420000 | 1980989 | -18.1% | 2 files | audio.wav=1920044 video.mp4=60945 |
| bitrate 1000 | flat | 10 s | 3170000 | 1980989 | -37.5% | 2 files | audio.wav=1920044 video.mp4=60945 |
| bitrate 2500 | flat | 10 s | 5045000 | 1980989 | -60.7% | 2 files | audio.wav=1920044 video.mp4=60945 |
| bitrate 1000 hrd | flat | 10 s | 3170000 | 3112842 | -1.8% | 2 files | audio.wav=1920044 video.mp4=1192798 |
| bitrate 1000 two-pass | flat | 10 s | 3170000 | 1980991 | -37.5% | 2 files; stats file 5772 B | audio.wav=1920044 video.mp4=60947 |
| bitrate 1000 crash-safe | flat | 10 s | 3170000 | 1981285 | -37.5% | 2 files | audio.wav=1920044 video.mp4=61241 |
