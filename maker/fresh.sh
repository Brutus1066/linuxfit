#!/bin/bash
# Compares the installers named in src/main.rs with the newest ones there are.
set -euo pipefail

source="$(dirname "$0")/src/main.rs"
old=0

# look NAME PAGE PATTERN: the newest match on the page must be in the source.
look() {
  local newest
  newest=$(curl -fsSL --retry 3 "$2" | grep -oP "$3" | sort -uV | tail -n 1)
  if [ -z "$newest" ]; then
    echo "$1: could not tell, the page has changed: $2"
    old=1
  elif grep -qF "$newest" "$source"; then
    echo "$1: $newest is the newest"
  else
    echo "$1: there is a newer one, $newest"
    old=1
  fi
}

look Mint https://mirrors.edge.kernel.org/linuxmint/stable/ '(?<=href=")[0-9.]+(?=/")' | sed 's/^/  /'
look Ubuntu https://releases.ubuntu.com/26.04/ 'ubuntu-[0-9.]+-desktop-amd64\.manifest'
look Debian https://cdimage.debian.org/debian-cd/current-live/amd64/iso-hybrid/ 'debian-live-[0-9.]+-amd64-gnome\.iso\.packages'
look Fedora https://dl.fedoraproject.org/pub/fedora/linux/releases/ '(?<=href=")[0-9]{2}(?=/")'
exit "$old"
