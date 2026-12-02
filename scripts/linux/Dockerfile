# The Linux build of Anyamp, made on any machine with Docker (a Mac included): nsh builds a Linux
# app's runner for the machine it runs on, so it runs here, on Ubuntu 24.04 x86_64 (GTK 4.14,
# WebKitGTK 6.0), the oldest system the app supports. scripts/release.sh uses it.
FROM --platform=linux/amd64 ubuntu:24.04

ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update && apt-get install -y --no-install-recommends \
      ca-certificates curl git rsync xz-utils build-essential pkg-config clang lld \
      libgtk-4-dev libwebkitgtk-6.0-dev libasound2-dev libdbus-1-dev libssl-dev \
    && rm -rf /var/lib/apt/lists/*

ENV RUSTUP_HOME=/opt/rustup CARGO_HOME=/opt/cargo PATH=/opt/cargo/bin:/root/.local/bin:/root/.nsh/bin:$PATH
RUN curl -fsSL https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable

# The same nsh as the Mac that releases (the app's crates pin it).
ARG NSH_VERSION=v0.8.0
RUN curl -fsSL https://nsh.dev/install.sh | NSH_VERSION=$NSH_VERSION sh && nsh --version

COPY build.sh /usr/local/bin/anyamp-build
RUN chmod +x /usr/local/bin/anyamp-build
ENTRYPOINT ["anyamp-build"]
