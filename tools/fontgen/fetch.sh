#!/bin/sh
# Downloads Noto Sans Regular and Bold and their licence, checks them, and makes
# runtime/kza_font.bin with kza-fontgen. Run from anywhere: sh tools/fontgen/fetch.sh
set -eu
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

fonts=https://raw.githubusercontent.com/notofonts/notofonts.github.io/main/fonts/NotoSans/unhinted/ttf
curl -fsSL -o "$work/Regular.ttf" "$fonts/NotoSans-Regular.ttf"
curl -fsSL -o "$work/Bold.ttf" "$fonts/NotoSans-Bold.ttf"
curl -fsSL -o "$work/OFL.txt" https://raw.githubusercontent.com/notofonts/latin-greek-cyrillic/main/OFL.txt

# The files kza_font.bin was made from (Noto Sans 2.015, December 2026).
(cd "$work" && shasum -a 256 -c - <<'EOF'
f3961a9cde016d41a4879aecda1474d3a36d6bf54fa0e4643de029cc2248b0e8  Regular.ttf
87cb2d84472a7d66da659ee47b6cdb9552326e8c128245231f191b6ac72529d9  Bold.ttf
cee9892f9f0cc8fe882c9e9537ee6a89621d86ee7ceaf70b02e2b2b1c25c061a  OFL.txt
EOF
)

cd "$here"
cargo run --quiet --release -- "$work/Regular.ttf" "$work/Bold.ttf" "$work/OFL.txt" \
    ../../runtime/kza_font.bin
