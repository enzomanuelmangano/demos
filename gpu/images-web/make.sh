#!/bin/sh
# The lighter versions of gpu/images' heavy pictures, which the web cuts and draws instead of them
# (tools/gpu-images-web.mjs, gpu/build.rs), under the same paths: JPEGs whatever their names say
# (gpu/src/bytes.rs `jpeg`). The iPhone keeps gpu/images. Also gpu/images/art-gallery/atlas-24.jpg and
# atlas-48.jpg, the mosaic's first atlases on the web, which need astcenc. Needs ImageMagick 7, cjpeg and python3.
#   gpu/images-web/make.sh [atlas]
set -eu
cd "$(dirname "$0")"
src=../images
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

# raw <path> <width> <height> <rows are deltas: 0|1>: a zlib RGB picture as a PPM.
raw() {
  python3 - "$src/$1" "$2" "$3" "$4" > "$tmp/in.ppm" <<'PY'
import sys, zlib
path, w, h, delta = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), sys.argv[4] == '1'
rows = bytearray(zlib.decompress(open(path, 'rb').read()))
assert len(rows) == w * h * 3, path
if delta:
    for i in range(w * 3, len(rows)):
        rows[i] = (rows[i] + rows[i - w * 3]) & 255
sys.stdout.buffer.write(b'P6\n%d %d\n255\n' % (w, h) + rows)
PY
  mkdir -p "$(dirname "$1")"
  cjpeg -quality 92 -optimize -progressive -sample 1x1 -outfile "$1" "$tmp/in.ppm"
}

if [ "${1:-}" = atlas ]; then
  astcenc -dl "$src/art-gallery/deduped-atlas.astc" "$tmp/atlas.png"
  magick "$tmp/atlas.png" -alpha off -filter Box -resize '960x600!' ppm:- | cjpeg -quality 80 -optimize -progressive -sample 1x1 -outfile "$src/art-gallery/atlas-24.jpg"
  magick "$tmp/atlas.png" -alpha off -filter Box -resize '1920x1200!' ppm:- | cjpeg -quality 85 -optimize -progressive -sample 1x1 -outfile "$src/art-gallery/atlas-48.jpg"
  exit
fi

raw light-on-painting/girl-with-a-pearl-earring-1200x1421.rgb8up.zlib 1200 1421 1
raw light-on-painting/nighthawks-1280x698.rgb8up.zlib 1280 698 1
for f in "$src"/github-onboarding/*.rgb8up.zlib "$src"/circular-carousel/*.rgb8.zlib; do
  size=${f##*-}; size=${size%%.*}
  case $f in *rgb8up*) delta=1 ;; *) delta=0 ;; esac
  raw "${f#"$src"/}" "${size%x*}" "${size#*x}" $delta
done
magick "$src/prequel-slider-unsplash-3540.jpg" -resize '2400x1600!' ppm:- | cjpeg -quality 86 -optimize -progressive -outfile prequel-slider-unsplash-3540.jpg
mkdir -p swipe-cards
for f in "$src"/swipe-cards/*.jpg; do
  magick "$f" -resize 960x ppm:- | cjpeg -quality 85 -optimize -progressive -outfile "swipe-cards/${f##*/}"
done
