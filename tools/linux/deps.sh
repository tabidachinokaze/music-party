#!/bin/bash
# 装编译、测试、打包要用的系统包（Debian/Ubuntu，要管理员权限）
set -euo pipefail
export DEBIAN_FRONTEND=noninteractive
apt-get update
apt-get -o Acquire::Retries=5 install -y --no-install-recommends \
  build-essential ca-certificates clang cmake curl file git openssl pkg-config \
  libasound2-dev libfontconfig-dev libfreetype-dev libssl-dev libwayland-dev \
  libx11-xcb-dev libxkbcommon-x11-dev libxcb1-dev libvulkan1 \
  mesa-vulkan-drivers xvfb xauth xdotool x11-utils imagemagick openbox dbus dbus-x11 \
  fonts-noto-cjk fonts-noto-color-emoji libnotify-bin python3-dbus python3-gi desktop-file-utils squashfs-tools xdg-utils
