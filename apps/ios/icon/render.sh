#!/bin/sh
# Draws the app icon of the iPhone from AppIcon.svg into the asset catalog:
# as it is, for the dark home screen, and in grey for the tinted one. The
# pictures are checked in; only whoever changes the icon needs rsvg-convert and
# ImageMagick.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
set_dir="$here/../RustyMail/Assets.xcassets/AppIcon.appiconset"

# $1 = file, $2 = ground, $3 = envelope. The App Store takes no alpha channel.
draw() {
    sed "s/#7A3E1D/$2/; s/#F6E7DA/$3/" "$here/AppIcon.svg" | rsvg-convert -w 1024 -h 1024 |
        magick - -alpha off -strip "PNG24:$set_dir/$1"
}

draw AppIcon.png '#7A3E1D' '#F6E7DA'
draw AppIcon-dark.png '#3B1D0C' '#F6E7DA'
draw AppIcon-tinted.png '#000000' '#FFFFFF'
