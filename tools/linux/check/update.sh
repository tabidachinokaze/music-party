#!/bin/bash
# 核对 AppImage 自己换新版：打两个包，用本机的假发布页走一遍 检查、下载、替换、重新打开。不联网
# 用法：update.sh <带 shot 功能的程序> [截图放哪里]
set -euo pipefail
bin=$(realpath "$1"); out=$(realpath -m "${2:-$(mktemp -d)}"); mkdir -p "$out"
cd "$(dirname "$0")/../../.."
if [ -z "${INSIDE:-}" ]; then
  export HOME=$(mktemp -d) XDG_RUNTIME_DIR=$(mktemp -d)
  unset WAYLAND_DISPLAY
  INSIDE=1 exec dbus-run-session -- xvfb-run -a -s "-screen 0 1440x900x24 -extension Composite" bash "$0" "$bin" "$out"
fi
work=$(mktemp -d); site=$work/site; mkdir -p "$site/latest/download" "$site/download/v9.9.9"
DIST=$work tools/linux/pack.sh "$bin" >/dev/null
old=$(ls "$work"/*.AppImage); app="$work/Music Party.AppImage"
new=$site/download/v9.9.9/music-party-9.9.9-linux-x86_64.AppImage; cp "$old" "$new"; printf '\nnew' >> "$new"; mv "$old" "$app"
tools/feed.sh "$new" > "$site/latest/download/latest-linux.yml"
cp docs/RELEASE-NOTES.md "$site/download/v9.9.9/"
port=$((20000 + RANDOM % 20000))
python3 -m http.server -b 127.0.0.1 -d "$site" $port >/dev/null 2>&1 & web=$!
trap 'kill $web $(jobs -p) 2>/dev/null; rm -rf "$work"' EXIT
openbox >/dev/null 2>&1 & sleep 1
mkfifo "$work/in"; exec 3<>"$work/in"
[ -e /dev/fuse ] || export APPIMAGE_EXTRACT_AND_RUN=1
export MP_UPDATE=http://127.0.0.1:$port MP_DEMO=1 MP_SILENT=1 MP_PAGE="settings" GPUI_KIT_DRIVER=stdin GPUI_KIT_DRIVER_SIZE=1100x800
"$app" <"$work/in" >"$out/update.log" 2>&1 & first=$!
say() { echo "$1" >&3; sleep "$2"; }
sleep 6
say "scroll 550 500 0 -30000" 1
# 设置里点检查，弹出更新内容；弹窗右下的按钮先是下载，下完变成重新打开
say "click 76 336" 3
for i in 1 2; do import -window root "$out/update$i.png"; say "click 651 643" 4; done
for _ in $(seq 40); do cmp -s "$app" "$new" && break; sleep 0.25; done
bad=0; ok() { local what=$1; shift; if "$@"; then echo "  对  $what"; else echo "  错  $what"; bad=1; fi; }
gone() { ! kill -0 $first 2>/dev/null; }
ok 程序文件换成了新的，还在原来的位置 cmp "$app" "$new"
ok 新的能运行 test -x "$app"
for _ in $(seq 40); do kill -0 $first 2>/dev/null || break; sleep 0.25; done
ok 旧的退出了 gone
sleep 6; pid=$(xprop -id "$(xdotool search --onlyvisible --class music-party | head -1)" _NET_WM_PID | grep -o '[0-9]*$')
ok 新的自己打开了 test "${pid:-$first}" != "$first"
ok 打开的是换好的那个 grep -zqx "APPIMAGE=$app" "/proc/${pid:-self}/environ"
kill "$pid" || true
exit $bad
