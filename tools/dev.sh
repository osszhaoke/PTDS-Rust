#!/bin/sh
# Project-local development environment; does not alter the invoking shell.
set -eu
ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd -P)
VERSION=$(sed -n 's/^channel = "\([0-9.]*\)".*/\1/p' "$ROOT/rust-toolchain.toml")
case "$VERSION" in ''|*[!0-9.]*) echo "Invalid pinned toolchain" >&2; exit 2;; esac
export CARGO_HOME="$ROOT/.tooling/cargo"
export RUSTUP_HOME="$ROOT/.tooling/rustup"
export CARGO_TARGET_DIR="$ROOT/target"
export TMPDIR="$ROOT/.tooling/tmp"
export RUSTUP_AUTO_INSTALL=0
export CARGO_NET_OFFLINE=true
export PYTHONDONTWRITEBYTECODE=1
export RUSTUP_DIST_SERVER=https://static.rust-lang.org
export RUSTUP_UPDATE_ROOT=https://static.rust-lang.org/rustup
unset RUSTUP_TOOLCHAIN RUSTC RUSTDOC RUSTC_WRAPPER RUSTC_WORKSPACE_WRAPPER RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
export PATH="$CARGO_HOME/bin:$PATH"
if [ ! -x "$CARGO_HOME/bin/rustup" ]; then
    echo "Project-local Rust toolchain is missing. No automatic install was attempted." >&2
    exit 3
fi
cd "$ROOT"
cmd=${1:-doctor}
if [ "$#" -gt 0 ]; then shift; fi
case "$cmd" in
    doctor) exec /usr/bin/python3 -B "$ROOT/tools/doctor.py" "$@" ;;
    rustup) exec "$CARGO_HOME/bin/rustup" "$@" ;;
    rustc|cargo|rustfmt|clippy-driver)
        exec "$CARGO_HOME/bin/rustup" run "$VERSION" "$cmd" "$@" ;;
    *) echo "Usage: tools/dev.sh {doctor|rustc|cargo|rustfmt|clippy-driver|rustup} [args]" >&2; exit 2 ;;
esac
