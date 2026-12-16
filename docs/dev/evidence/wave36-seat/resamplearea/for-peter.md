# For Peter: RESAMPLE-AREA (SR1411-SR1413)

Previews no longer sparkle on fine detail.

A picture shown smaller than it was shot (a 1080p clip in the editor's preview, a preview or export at a smaller size, a
second-size clip fitted into the project) used to keep one source pixel and drop the rest, so fine detail crawled and
glittered as it moved. Now every pixel shown is the exact average of the pixels it covers. On a finely striped picture
panned slowly, the picture changed by 20.4 levels a pixel from one frame to the next before, and by 4.2 now (out of 255).

Still the old way for now, each owed by name: the small clip thumbnails on the timeline (RESAMPLE-AREA-HEADS; still pictures,
so they do not shimmer), proxies and half-size or scaled-preset exports (RESAMPLE-AREA-EXPORT), a picture-in-picture shrunk
on the track (RESAMPLE-AREA-PIP), a stretch that shrinks one side and grows the other (RESAMPLE-AREA-MIXED), Matrix's hover
cards (they can opt in when they land), and a 4K source while playing live (it stays crisp-but-sparkly until
RESAMPLE-AREA-FAST makes the average fast enough).
