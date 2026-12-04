# Build environment for Choumai's AppImage (`npm run release`, scripts/appimage.mjs).
#
# An AppImage runs on any distribution whose glibc is at least as new as the one it was built
# against. Ubuntu 22.04 has glibc 2.35, so the AppImage runs on distributions from about 2022 on.
# (Built on a current distribution it needed glibc 2.43 and failed on Void Linux.)
#
# Only the toolchain lives in the image. The source, caches and outputs are mounted from the
# project folder at run time, so rebuilding the image never touches them.
FROM docker.io/library/ubuntu:22.04

ARG RUST_VERSION=1.100.0
ARG NODE_VERSION=22.23.1

ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update \
 && apt-get install -y --no-install-recommends \
      build-essential ca-certificates curl file pkg-config xz-utils patchelf \
      libwebkit2gtk-4.1-dev libgtk-3-dev librsvg2-dev libssl-dev \
      libayatana-appindicator3-dev \
 && rm -rf /var/lib/apt/lists/*

# Rust, readable by any user (the build runs as the host user through --userns=keep-id).
ENV RUSTUP_HOME=/opt/rustup PATH=/opt/cargo/bin:/opt/node/bin:$PATH
RUN curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs -o /tmp/rustup-init.sh \
 && CARGO_HOME=/opt/cargo sh /tmp/rustup-init.sh -y --no-modify-path --profile minimal \
      --default-toolchain "$RUST_VERSION" \
 && rm /tmp/rustup-init.sh \
 && chmod -R a+rX /opt/rustup /opt/cargo

# Node from nodejs.org (22.04's own is too old for Vite), checked against the published sums.
RUN cd /tmp \
 && curl -fsSLO "https://nodejs.org/dist/v$NODE_VERSION/node-v$NODE_VERSION-linux-x64.tar.xz" \
 && curl -fsSLO "https://nodejs.org/dist/v$NODE_VERSION/SHASUMS256.txt" \
 && grep " node-v$NODE_VERSION-linux-x64.tar.xz\$" SHASUMS256.txt | sha256sum -c - \
 && mkdir /opt/node \
 && tar -xJf "node-v$NODE_VERSION-linux-x64.tar.xz" -C /opt/node --strip-components=1 \
 && rm "node-v$NODE_VERSION-linux-x64.tar.xz" SHASUMS256.txt

WORKDIR /build/choumai
