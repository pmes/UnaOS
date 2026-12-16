# STRIAUNITEDK (SR10259): view::magnets_of on the host (scratch crate magbench, release build, Instant over 20 calls, timeline_core at 30b243bcb)

Each audio track: 10 s clips over the whole length, one peak table at 100 buckets/s with a spike every 0.5 s; tb 1001/30000.

tracks=1 minutes=10 ticks_per_track=18000 clips_per_track=60 magnets=1200 mean_us=359
tracks=2 minutes=30 ticks_per_track=54000 clips_per_track=180 magnets=7200 mean_us=1671
tracks=4 minutes=60 ticks_per_track=108000 clips_per_track=360 magnets=28800 mean_us=6676
tracks=8 minutes=120 ticks_per_track=216000 clips_per_track=720 magnets=115200 mean_us=27911
