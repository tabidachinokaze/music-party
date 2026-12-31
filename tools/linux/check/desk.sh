#!/bin/bash
# 在虚拟桌面里核对 Linux 的桌面功能：托盘、媒体控制、提醒、单实例、藏起和叫回、桌面歌词、小窗。
# 只用演示数据，不联网，不出声。用法：desk.sh <程序> [截图放哪里]
set -uo pipefail
export LC_ALL=C.UTF-8
bin=$(realpath "$1"); out=$(realpath -m "${2:-$(mktemp -d)}"); mkdir -p "$out"
here=$(dirname "$(realpath "$0")")
if [ -z "${INSIDE:-}" ]; then
  export HOME=$(mktemp -d) XDG_RUNTIME_DIR=$(mktemp -d)
  unset WAYLAND_DISPLAY
  INSIDE=1 exec dbus-run-session -- xvfb-run -a -s "-screen 0 1440x900x24 -extension Composite" bash "$0" "$bin" "$out"
fi
bad=0
ok() { if [ "$2" = "$3" ]; then echo "  对  $1"; else echo "  错  $1：应当是「$3」，得到「$2」"; bad=1; fi; }
has() { if grep -qE -- "$3" <<<"$2"; then echo "  对  $1"; else echo "  错  $1：没有「$3」，得到「${2:0:300}」"; bad=1; fi; }
until_ok() { for _ in $(seq 40); do eval "$1" >/dev/null 2>&1 && return 0; sleep 0.25; done; return 1; }
prop() { dbus-send --session --print-reply=literal --dest=org.mpris.MediaPlayer2.music_party /org/mpris/MediaPlayer2 org.freedesktop.DBus.Properties.Get string:org.mpris.MediaPlayer2.Player "string:$1" 2>&1; }
play() { dbus-send --session --print-reply --dest=org.mpris.MediaPlayer2.music_party /org/mpris/MediaPlayer2 org.mpris.MediaPlayer2.Player."$1" >/dev/null 2>&1; sleep 0.7; }
# 按标题找看得见的窗口。xdotool 读不了中文标题，自己读
seen() {
  local w
  for w in $(xdotool search --onlyvisible --class music-party 2>/dev/null); do
    xprop -id "$w" -f _NET_WM_NAME 8u _NET_WM_NAME 2>/dev/null | grep -qF "\"$1\"" && echo "$w" && return 0
  done
  return 1
}
# 窗口在屏幕上的位置和大小，放进 X Y WIDTH HEIGHT。xdotool 会把边框多算一遍
where() { read -r X Y WIDTH HEIGHT < <(xwininfo -id "$1" | awk '/Absolute.*X:/{x=$NF} /Absolute.*Y:/{y=$NF} /Width:/{w=$2} /Height:/{print x, y, w, $2}'); }
shot() { import -window root "$out/$1.png"; }

openbox >/dev/null 2>&1 & picom --backend xrender >/dev/null 2>&1 &
log=$(mktemp); python3 "$here/fakes.py" "$log" & sleep 1.5
export MP_DEMO=1 MP_SILENT=1 MP_ACCOUNT=demo MP_STATE=$(mktemp -d) MP_LOG=1
MP_PAGE="${PAGE:-empty player note} en" "$bin" >"$out/desk.log" 2>&1 & app=$!
# 演示数据在窗口打开以后才换成英文，主窗口的标题还是中文，正好和小窗分得开
until_ok 'seen 一起听' || { cat "$out/desk.log"; exit 1; }
sleep 3; main=$(seen 一起听); shot main

echo 托盘
has 登记了托盘图标 "$(cat "$log")" '^tray '
item=$(sed -n 's/^tray //p' "$log" | head -1)
menu() { dbus-send --session --print-reply --dest="$item" /MenuBar com.canonical.dbusmenu.GetLayout int32:0 int32:-1 array:string:label 2>&1; }
has 菜单有退出 "$(menu)" 'Quit'
id_of() { menu | grep -B8 "string \"$1\"" | grep -oP 'int32 \K\d+' | tail -1; }
# 菜单刚变过时，头一次读到的可能还是旧编号
click() { menu >/dev/null; sleep 0.3; dbus-send --session --print-reply --dest="$item" /MenuBar com.canonical.dbusmenu.Event int32:"$(id_of "$1")" string:clicked variant:string: uint32:0 >/dev/null 2>&1; sleep 1.5; }

echo 私信通知
until_ok 'grep -q "note.*send to" "$log"'
has 标题是人，正文转义，带回复框 "$(grep '^note' "$log" | head -1)" '\| .+ \| .*&lt;b&gt;&amp; \| .*inline-reply'
has 回复过的收走 "$(cat "$log")" '^close 7$'
has 没发出去的说一声 "$(grep '^note' "$log")" "Couldn't send to"
sleep 5.5; shot reply

echo 媒体控制
was=$(prop PlaybackStatus | xargs); has 有播放状态 "$was" 'Playing|Paused'
has 有歌名 "$(prop Metadata)" 'xesam:title'
for k in mpris:length xesam:album xesam:url; do has "有 $k" "$(prop Metadata)" "$k"; done
has 歌词带时间 "$(prop Metadata)" '\[[0-9]{2}:[0-9]{2}\.[0-9]{2}\]'
at() { prop Position | grep -oP 'int64 \K-?\d+'; }
# 自己听的演示不出声，进度停着；房间的进度按时钟走
room=$(prop CanGoNext | grep -c false)
seeks() { timeout 3 dbus-monitor --session "interface='org.mpris.MediaPlayer2.Player',member='Seeked'" 2>/dev/null | grep -c member=Seeked; }
if [ "$room" = 1 ]; then
  play Pause; p=$(at); ok 停了自己的声音，不发跳转通知 "$(seeks)" 0; ok 停着时进度不走 "$(at)" "$p"
  play Play; [ $(($(at) - p)) -gt 3000000 ]; ok 接着听时跟上房间 $? 0; was=$(prop PlaybackStatus | xargs)
# 演示房间定时重取，每次都回到同一个进度，正好碰上就再量一次
  for _ in 1 2; do p=$(at); sleep 2; q=$(at); [ $((q - p)) -gt 0 ] && break; done
  [ $((q - p)) -gt 1700000 ] && [ $((q - p)) -lt 2400000 ]; ok "房间的进度在走（两秒走了 $((q - p)) 微秒）" $? 0
  ok 走得稳时不发跳转通知 "$(seeks)" 0
fi
play PlayPause; now=$(prop PlaybackStatus | xargs)
[ "$was" != "$now" ]; ok 播放键能切换 $? 0
if [ "$room" = 0 ]; then a=$(prop Metadata | grep -A1 title); play Next; b=$(prop Metadata | grep -A1 title)
[ "$a" != "$b" ]; ok 下一首换了歌 $? 0; fi
track() { prop Metadata | grep -oP '/org/musicparty/track/\d+'; }
goto() { dbus-send --session --print-reply --dest=org.mpris.MediaPlayer2.music_party /org/mpris/MediaPlayer2 org.mpris.MediaPlayer2.Player.SetPosition "objpath:$1" "int64:$2" >/dev/null 2>&1; sleep 1.2; }
near() { [ $(($(at) - $1)) -ge 0 ] && [ $(($(at) - $1)) -lt 4000000 ]; }
if [ "$room" = 0 ]; then
  has 自己听时能拖 "$(prop CanSeek)" true
  goto "$(track)" 60000000; near 60000000; ok "拖到一分钟（$(at)）" $? 0
  goto /org/musicparty/track/99999 5000000; near 60000000; ok 曲目不对就不动 $? 0
  dbus-send --session --print-reply --dest=org.mpris.MediaPlayer2.music_party /org/mpris/MediaPlayer2 org.mpris.MediaPlayer2.Player.Seek int64:-30000000 >/dev/null 2>&1; sleep 1.2
  near 30000000; ok "往回 30 秒（$(at)）" $? 0
  id() { prop Metadata | grep -oP 'song\?id=\K\d+'; }
  # 从外面点开一首：马上放它，上一首和后面的队列都还在
  old=$(id); play Next; after=$(id); play Previous; new=4105; [ "$old" = 4105 ] || [ "$after" = 4105 ] && new=4103
  timeout 10 "$bin" "orpheus://song/$new" >/dev/null 2>&1; sleep 2; ok 点开的歌马上放 "$(id)" "$new"
  play Next; ok 放完接着原来的队列 "$(id)" "$after"
  play Previous; play Previous; ok 原来那首也还在 "$(id)" "$old"
else
  has 房间里不能拖 "$(prop CanSeek)" false
  p=$(at); goto "$(track)" 170000000; [ "$(at)" -lt 160000000 ]; ok 房间里拖了也不动 $? 0
fi

echo 收起和叫回
where "$main"; x0=$X y0=$Y
# 点窗口管理器画的关闭按钮
xdotool mousemove $((X + WIDTH - 10)) $((Y - 10)) click 1; sleep 2
ok 关窗后收进托盘 "$(seen 一起听)" ""
kill -0 $app; ok 程序还开着 $? 0
has 第一次收起时提醒 "$(grep '^note' "$log")" 'playing'
sleep 4; ok 点提醒叫回窗口 "$(seen 一起听)" "$main"
xdotool mousemove $((X + WIDTH - 10)) $((Y - 10)) click 1; sleep 1.5; ok 再次收起 "$(seen 一起听)" ""
# 演示用的程序平时不找已经开着的那个，带上邀请链接才找
link="orpheus://$(printf '{"cmd":"listentogether","roomId":"demo","inviterId":"1101"}' | base64 -w0)"
timeout 10 "$bin" "$link" >/dev/null 2>&1; ok 再开一次，交出邀请就退出 $? 0
sleep 1.5; ok 窗口被叫回来 "$(seen 一起听)" "$main"
where "$main"; ok 回到原来的位置 "$X,$Y" "$x0,$y0"

echo 桌面歌词
click "Desktop lyrics"; sleep 1; shot words
w=$(seen "Desktop lyrics"); [ -n "$w" ]; ok 歌词窗口出来了 $? 0
if [ -n "$w" ]; then
  where "$w"; cx=$((X + WIDTH / 2)) cy=$((Y + HEIGHT / 2))
  xdotool mousemove $cx $cy; sleep 1; shot words-hover
  ok 没锁时接得住鼠标 "$(xdotool getmouselocation --shell | sed -n 's/WINDOW=//p')" "$w"
  has 菜单里有锁定 "$(menu)" 'Lock'
  lock=$(menu | grep -oP 'string "\KLock[^"]*' | head -1); xdotool mousemove 5 5; click "$lock"; xdotool mousemove $((X + 60)) $cy; sleep 1; shot words-lock
  [ "$(xdotool getmouselocation --shell | sed -n 's/WINDOW=//p')" != "$w" ]; ok 锁上后鼠标穿过去 $? 0
  click "Desktop lyrics"; ok 歌词关掉了 "$(seen 'Desktop lyrics')" ""
fi

echo 小窗
click "Mini player"; until_ok '[ -n "$(seen "Music Party")" ] && [ -z "$(seen 一起听)" ]'; shot mini
m=$(seen "Music Party"); [ -n "$m" ] && [ -z "$(seen 一起听)" ]; ok 小窗出来，主窗口藏起 $? 0
click "Open window"; sleep 1; ok 切回主窗口 "$(seen 一起听)" "$main"

echo 退出
click Quit; until_ok "! kill -0 $app"; kill -0 $app 2>/dev/null; ok 从托盘退出 $? 1
ls "$XDG_RUNTIME_DIR"/*.sock >/dev/null 2>&1; ok 套接字收走了 $? 2
grep -i "panick\|ERROR" "$out/desk.log" | grep -v "xinput mouse\|screen mode info" | head -5
exit $bad
