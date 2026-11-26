# Build environment for Linux release binaries.
# Ubuntu 22.04 (glibc 2.35), the oldest still-supported mainstream baseline:
# the GUI runs on Ubuntu 22.04+, Debian 12+, Linux Mint 21+, Fedora 36+ and newer.
# The base image is pinned by digest; the Rust version comes from rust-toolchain.toml.
FROM ubuntu@sha256:b000e69a50ff940390233025e7a337fb8469b509e2334fa4d018ac30f3e18cdb

ARG RUST_VERSION
RUN apt-get update \
 && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends ca-certificates curl gcc libc6-dev pkg-config git \
 && rm -rf /var/lib/apt/lists/*
ENV RUSTUP_HOME=/opt/rustup CARGO_HOME=/opt/cargo PATH=/opt/cargo/bin:$PATH
RUN curl -fsSL https://sh.rustup.rs -o /tmp/rustup-init.sh \
 && sh /tmp/rustup-init.sh -y --no-modify-path --profile minimal --default-toolchain "$RUST_VERSION" \
 && rm /tmp/rustup-init.sh \
 && chmod -R a+rwX /opt/rustup /opt/cargo
