#!/bin/bash
# 在容器里编译、测试、打包 Linux 版。源码挂在 /src，产物放在 /build/target，不和 Windows 的混在一起
# 用法：build.sh check | test | release
set -e
cd /src
case "${1:-check}" in
check) cargo build --features shot --bin music-party --message-format short ;;
test) cargo test --lib --bins --features shot --message-format short ;;
release) cargo build --release --bin music-party --message-format short ;;
esac
