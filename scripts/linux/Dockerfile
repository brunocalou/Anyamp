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

# The same nsh as the Mac that releases: the nightly built from the commit the app's crates pin
# (Cargo.toml's `rev`, which scripts/release.sh passes as NSH_REV; a new one installs it again).
ARG NSH_REV
RUN test -n "$NSH_REV" \
    && curl -fsSL https://nsh.dev/install.sh | sh -s -- --nightly \
    && nsh --version | grep -q "$(echo "$NSH_REV" | cut -c1-7)" \
    || { echo "the nightly nsh is not built from $NSH_REV: move Cargo.toml's rev to it" >&2; exit 1; }

COPY build.sh /usr/local/bin/anyamp-build
RUN chmod +x /usr/local/bin/anyamp-build
ENTRYPOINT ["anyamp-build"]
