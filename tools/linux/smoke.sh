#!/bin/bash
# 用演示数据把窗口打开一遍，截图，再关掉。没有显卡也能跑
# 用法：smoke.sh <程序> [截图放哪里]
set -euo pipefail
bin=$(realpath "$1"); out=${2:-$(mktemp -d)}; mkdir -p "$out"
export MP_DEMO=1 MP_SILENT=1 LIBGL_ALWAYS_SOFTWARE=1 HOME=$(mktemp -d) XDG_RUNTIME_DIR=$(mktemp -d)
unset WAYLAND_DISPLAY
# 关掉合成扩展：旧版 Mesa 的软件渲染画不了带透明的窗口，真显卡没有这个问题
exec dbus-run-session -- xvfb-run -a -s "-screen 0 1440x900x24 -extension Composite" bash -euo pipefail -c '
  openbox & sleep 1
  MP_PAGE="room zh-TW" "$0" > "$1/log.txt" 2>&1 & pid=$!
  for _ in $(seq 60); do
    win=$(xdotool search --onlyvisible --class music-party 2>/dev/null | head -1 || true)
    [ -n "$win" ] && break
    kill -0 $pid || { cat "$1/log.txt"; exit 1; }
    sleep 0.5
  done
  [ -n "$win" ]
  sleep 4
  import -window root "$1/room.png"
  # 画出来的东西不会只有几种颜色
  n=$(identify -format %k "$1/room.png"); echo "colors: $n"; [ "$n" -gt 2000 ]
  kill -0 $pid
  kill $pid
' "$bin" "$out"
