# JPEG-DCT-SCALE — photos get their card picture faster, and big ones get one at all (SR1489-SR1490)

A photo's small picture on the hover card and in the map is now made from the photo decoded at an eighth (or a
quarter, or a half) of its size, the way every thumbnailer does it, instead of decoding all of it and shrinking.

| the photo | before | now |
|---|---|---|
| a 17.6 MB, 24-megapixel camera-size JPEG | 0.63 s and 240 MB of memory | 0.17 s and 30 MB |
| an 8192 x 4096 photo (the old size limit) | 0.77 s and 336 MB | 0.11 s and 24 MB |
| a 100-megapixel photo | no picture (too big): words only | a picture, 0.12 s and 56 MB |

The picture looks the same: on average within about 1 level in 255 of what it was. At a hard edge it can differ by
more for a pixel, because the reduced decode works in blocks of 8 pixels.

The full decode (opening a photo to view it) is unchanged, byte for byte.

Which photos still get no picture, and why: a very large PROGRESSIVE JPEG (above about 16 to 33 megapixels, depending
on its colour layout), because such a file must keep all of its decoded data in memory at once; it shows its words.

Still owed:
- **THUMB-ORIENTATION.** A phone photo taken sideways shows sideways on the card. Facet turns it when you open it;
  the card's picture (before this change and after it) does not yet.
- **PROGRESSIVE-COEF-STREAM.** It would lift the progressive limit above: decode a progressive file's scans in
  horizontal bands, keeping only one band's data at a time. Not done: it changes how the decoder walks a progressive
  file.
- **The bench.** It runs the fetched-picture suites once on this change (bench-note.md).
