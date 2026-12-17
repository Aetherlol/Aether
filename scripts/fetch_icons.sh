#!/bin/sh
cd "$(dirname "$0")/../assets/icons" || exit 1
for f in *.svg; do
  curl -fsSL "https://raw.githubusercontent.com/lucide-icons/lucide/main/icons/$f" -o "$f.new" && mv "$f.new" "$f" && echo "updated $f" || { rm -f "$f.new"; echo "kept $f"; }
done
