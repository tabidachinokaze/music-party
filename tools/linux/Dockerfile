# 编译和测试 Linux 版用的环境。用 22.04 是为了让编出来的程序在较旧的系统上也能打开
FROM ubuntu:22.04
# 连官方源慢的话，用 --build-arg APT=镜像站 --build-arg RUSTUP=镜像站
ARG APT=http://archive.ubuntu.com/ubuntu
ARG RUSTUP=https://static.rust-lang.org
COPY deps.sh /tmp/deps.sh
RUN sed -i "s|http://archive.ubuntu.com/ubuntu|$APT|; s|http://security.ubuntu.com/ubuntu|$APT|" /etc/apt/sources.list \
 && bash /tmp/deps.sh && rm -rf /var/lib/apt/lists/*
RUN curl -sSf https://sh.rustup.rs | RUSTUP_DIST_SERVER=$RUSTUP sh -s -- -y --profile minimal --default-toolchain 1.100.1
ENV PATH=/root/.cargo/bin:$PATH CARGO_TARGET_DIR=/build/target
WORKDIR /src
