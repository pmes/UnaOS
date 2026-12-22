#!/bin/bash
# STILL-TIFF (SR1702): the files of still_core/tests/fixtures/tiff, by ImageMagick 6 and Pillow, nothing fetched. $1 = an empty folder.
#   for f in *.tif; do convert $f[0] -depth 8 rgba:$ORACLE/$(basename $f .tif).rgba; done
#   TIFF_ORACLE=$ORACLE cargo test -p still_core --features tiff --test tiff -- --ignored --nocapture
set -e
cd "$1"
python3 - <<'P'
from PIL import Image
W, H = 61, 43
im = Image.new('RGBA', (W, H))
im.putdata([((x*4) % 256, (y*6) % 256, (x*y) % 256, 255 if x > 20 else (x*12) % 256) for y in range(H) for x in range(W)])
rgb = im.convert('RGB'); im.save('a.png'); g = rgb.convert('L'); b = rgb.convert('1')
for c in ['raw', 'group3', 'group4', 'tiff_ccitt', 'packbits']: b.save('bit-%s.tif' % c, compression=c)
for c in ['raw', 'tiff_lzw', 'jpeg']: g.save('gray-%s.tif' % c, compression=c)
for c in ['packbits', 'jpeg']: rgb.save('rgb-%s.tif' % c, compression=c)
im.save('rgba-tiff_adobe_deflate.tif', compression='tiff_adobe_deflate')
rgb.convert('P').save('pal.tif', compression='tiff_lzw'); rgb.convert('CMYK').save('cmyk.tif', compression='tiff_lzw'); im.convert('LA').save('la.tif')
Image.new('I;16', (W, H), 4000).save('i16.tif'); Image.new('F', (W, H), .5).save('f32.tif')
P
A="a.png -alpha off"
convert a.png -depth 16 -compress zip rgba16.tif
convert $A -define tiff:tile-geometry=16x16 -compress lzw tiled.tif
convert $A -interlace plane -compress lzw planar.tif
convert $A -endian MSB -compress zip msb.tif
convert $A -define tiff:predictor=2 -compress lzw pred2.tif
convert $A -define tiff:tile-geometry=16x16 -compress jpeg jtiled.tif
convert $A -compress jpeg -sampling-factor 2x2 j420.tif
convert a.png -alpha associate -compress lzw assoc.tif
convert $A -colorspace gray -depth 4 -compress none g4.tif
convert $A -orient RightTop -compress lzw orient.tif
convert $A -depth 16 -define tiff:predictor=2 -compress lzw p16.tif
convert $A -monochrome -define tiff:fill-order=lsb -compress group4 lsb.tif
convert $A -monochrome -negate -define quantum:polarity=min-is-white -compress group4 miniswhite.tif
