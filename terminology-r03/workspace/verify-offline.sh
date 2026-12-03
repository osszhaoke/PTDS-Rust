#!/bin/sh
set -eu
workspace_root=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
tool_dir=${PTDS_P0_TOOLCHAIN:-/Users/osszhaoke/Downloads/000-PTDS-Rust.04/.tooling/rustup/toolchains/1.99.1-aarch64-apple-darwin/bin}
: "${CARGO_HOME:=$workspace_root/.cargo-home}"
: "${CARGO_TARGET_DIR:=$workspace_root/target}"
export RUSTC="$tool_dir/rustc" RUSTDOC="$tool_dir/rustdoc" CARGO_HOME CARGO_TARGET_DIR CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0
cd "$workspace_root"
exec "$tool_dir/cargo" test --offline --locked --manifest-path Cargo.toml "$@"
