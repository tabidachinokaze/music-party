#!/bin/bash
# 写出更新说明（latest.yml / latest-linux.yml）。Electron 版和现在的版本都读它
# 用法：feed.sh <安装包> > latest.yml
set -euo pipefail
f=$1; name=$(basename "$f")
ver=$(sed -n 's/^music-party-\([0-9][0-9.]*\)-.*/\1/p' <<<"$name")
[ -n "$ver" ]
sum=$(openssl dgst -sha512 -binary "$f" | base64 -w0)
cat <<EOF
version: $ver
files:
  - url: $name
    sha512: $sum
    size: $(stat -c %s "$f")
path: $name
sha512: $sum
releaseDate: '$(date -u +%Y-%m-%dT%H:%M:%S.000Z)'
EOF
