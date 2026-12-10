# Cross-build environment for the Windows x64 release (MinGW-w64 toolchain).
# Same pinned Ubuntu 22.04 base as packaging/linux/Dockerfile.
FROM ubuntu@sha256:b000e69a50ff940390233025e7a337fb8469b509e2334fa4d018ac30f3e18cdb

ARG RUST_VERSION
RUN apt-get update \
 && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends ca-certificates curl gcc libc6-dev pkg-config git \
    gcc-mingw-w64-x86-64 binutils-mingw-w64-x86-64 \
 && rm -rf /var/lib/apt/lists/*
ENV RUSTUP_HOME=/opt/rustup CARGO_HOME=/opt/cargo PATH=/opt/cargo/bin:$PATH
RUN curl -fsSL https://sh.rustup.rs -o /tmp/rustup-init.sh \
 && sh /tmp/rustup-init.sh -y --no-modify-path --profile minimal --default-toolchain "$RUST_VERSION" --target x86_64-pc-windows-gnu \
 && rm /tmp/rustup-init.sh \
 && chmod -R a+rwX /opt/rustup /opt/cargo
