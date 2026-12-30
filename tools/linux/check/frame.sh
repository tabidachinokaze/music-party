#!/bin/bash
# 在虚拟桌面里核对主窗口关掉再打开，还在原来的地方、原来的大小、是不是最大化。
# 只用演示数据。用法：frame.sh <程序>
set -uo pipefail
export LC_ALL=C.UTF-8
bin=$(realpath "$1")
if [ -z "${INSIDE:-}" ]; then
  export HOME=$(mktemp -d) XDG_RUNTIME_DIR=$(mktemp -d)
  unset WAYLAND_DISPLAY
  INSIDE=1 exec dbus-run-session -- xvfb-run -a -s "-screen 0 1440x900x24 -extension Composite" bash "$0" "$bin"
fi
bad=0
ok() { if [ "$2" = "$3" ]; then echo "  对  $1：$2"; else echo "  错  $1：应当是「$3」，得到「$2」"; bad=1; fi; }
where() { xwininfo -id "$win" | awk '/Absolute.*X:/{x=$NF} /Absolute.*Y:/{y=$NF} /Width:/{w=$2} /Height:/{print x, y, w, $2}'; }
big() { xprop -id "$win" _NET_WM_STATE | grep -c MAXIMIZED_VERT; }
open() {
  "$bin" >/dev/null 2>&1 & app=$!; win=
  for _ in $(seq 60); do win=$(xdotool search --onlyvisible --class music-party 2>/dev/null | head -1); [ -n "$win" ] && break; sleep 0.25; done
  [ -n "$win" ] || { echo "  错  窗口没有打开"; exit 1; }
  sleep 2
}
press() { xdotool windowfocus --sync "$win" key "$1"; sleep 1; }
shut() {
  press alt+F4
  for _ in $(seq 20); do kill -0 $app 2>/dev/null || break; sleep 0.25; done
  if kill -0 $app 2>/dev/null; then echo "  错  关闭后没有退出"; bad=1; kill $app; fi
  wait $app 2>/dev/null; echo "      记下 $(cat "$MP_STATE/window.json" 2>/dev/null)"
}
# 给窗口管理器配两个快捷键：最大化和关闭
cat > "$HOME/rc.xml" <<'X'
<openbox_config xmlns="http://openbox.org/3.4/rc"><keyboard>
<keybind key="W-m"><action name="ToggleMaximize"/></keybind><keybind key="A-F4"><action name="Close"/></keybind>
</keyboard></openbox_config>
X
openbox --config-file "$HOME/rc.xml" >/dev/null 2>&1 & sleep 1
export MP_DEMO=1 MP_SILENT=1 MP_STATE=$(mktemp -d) LIBGL_ALWAYS_SOFTWARE=1
open; first=$(where); xdotool windowmove "$win" 137 61; sleep 1; shut
open; ok 默认不记 "$(where) $(ls "$MP_STATE" | grep -c window)" "$first 0"; shut
echo '{"place":true}' > "$MP_STATE/prefs.json"; open
xdotool windowsize "$win" 903 777 windowmove "$win" 137 61; sleep 1; want=$(where); shut
open; ok 位置和大小 "$(where)" "$want"
press super+m; shut
open; ok 还是最大化 "$(big)" 1
press super+m; ok 还原后的大小 "$(where)" "$want"; shut
open; ok 再开一次 "$(where)" "$want"; kill $app
exit $bad
