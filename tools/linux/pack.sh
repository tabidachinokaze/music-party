#!/bin/bash
# 把编好的正式版打成 AppImage，放在 dist。用法：pack.sh [编好的程序]
set -euo pipefail
cd "$(dirname "$0")/../.."
bin=${1:-${CARGO_TARGET_DIR:-target}/release/music-party}
ver=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
out=${DIST:-dist}/music-party-$ver-linux-x86_64.AppImage
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
app=$work/app; chmod 755 "$work"

# 打开 AppImage 的那一小段程序，静态编译，不需要系统装 libfuse2
curl -fsSL --retry 5 -o "$work/runtime" https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64
echo "2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d  $work/runtime" | sha256sum -c --quiet

install -Dm755 "$bin" "$app/usr/bin/music-party"
install -Dm644 assets/icon.png "$app/music-party.png"
install -Dm644 tools/linux/music-party.desktop "$app/music-party.desktop"
install -Dm644 LICENSE "$app/usr/share/doc/music-party/LICENSE.txt"
install -Dm644 THIRD_PARTY_NOTICES.md "$app/usr/share/doc/music-party/THIRD_PARTY_NOTICES.txt"
# 不是每个系统都装了的库带上；显卡、声音、X11 这些必须用系统自己的
mkdir -p "$app/usr/lib"
for n in libxkbcommon.so.0 libxkbcommon-x11.so.0 libxcb-xkb.so.1; do
  cp -L "$(ldd "$bin" | awk -v n=$n '$1 == n { print $3 }')" "$app/usr/lib/$n"
done
ln -s usr/bin/music-party "$app/AppRun"
ln -s music-party.png "$app/.DirIcon"
desktop-file-validate "$app/music-party.desktop"

mkdir -p "$(dirname "$out")"
mksquashfs "$app" "$work/fs" -root-owned -noappend -comp zstd -Xcompression-level 19 -quiet -no-progress
cat "$work/runtime" "$work/fs" > "$out"
chmod 755 "$out"
ls -l "$out"
