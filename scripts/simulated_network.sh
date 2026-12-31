#!/bin/sh
# Builds Watchling for Linux and puts it into the simulated home. Needs Docker, and `rustup target add` for the target.
set -eu
cd "$(dirname "$0")/.."
[ "$(docker version -f '{{.Server.Arch}}')" = arm64 ] && arch=aarch64 || arch=x86_64
export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld
cargo build --release -p watchling --target $arch-unknown-linux-musl
printf 'FROM python:3.13-slim\nRUN apt-get update -qq && apt-get install -yqq --no-install-recommends iproute2 procps\n' | docker build -q -t watchling-home - >/dev/null
# --network none: it can't reach a real network.
exec docker run --rm --pull never --privileged --network none -v "$PWD":/engine:ro -v "$PWD/target/$arch-unknown-linux-musl/release/watchling":/watchling:ro \
    watchling-home python3 /engine/scripts/simulated_network.py "$@"
