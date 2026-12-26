#!/usr/bin/env bash
# A small library for the walk, in "$1": pages drawn here, in each format the server passes on or converts.
set -euo pipefail
out=$1
work=$(mktemp -d)
page() { # file, size, colour, text
  convert -size "$2" "xc:$3" -gravity center -fill black -pointsize 90 -annotate +0+0 "$4" \
    -fill none -stroke black -strokewidth 6 -draw "circle 400,300 400,180" "$1"
}
chapter() { # series, chapter, format, count, size
  local dir=$work/c; rm -rf "$dir"; mkdir -p "$dir" "$out/$1"
  for n in $(seq "$4"); do
    page "$work/p.png" "$5" "hsl($((n * 40)),60%,85%)" "$1\n$2\n$3 page $n"
    local to; to=$dir/$(printf %03d "$n")
    case $3 in
      avif) avifenc -s 9 "$work/p.png" "$to.avif" > /dev/null ;;
      jxl) cjxl -e 3 "$work/p.png" "$to.jxl" 2> /dev/null ;;
      *) convert "$work/p.png" "$to.$3" ;;
    esac
  done
  (cd "$dir" && zip -q0r "$out/$1/$2.cbz" .)
}
chapter "Paper Moon" "Chapter 001" jpg 5 800x1200
chapter "Paper Moon" "Chapter 002" avif 4 800x1200
chapter "Paper Moon" "Chapter 003" jxl 4 800x1200
chapter "Paper Moon" "Chapter 005" webp 3 800x1200
chapter "Tall Tower" "Chapter 001" jpg 4 800x2600
chapter "Tall Tower" "Chapter 002" jpg 3 800x2600
rm -rf "$work"
