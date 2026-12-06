#!/bin/sh
# From a clean writable output root, run the locked, offline synthetic Store journey.
set -eu
test "$#" -eq 3 || { echo 'usage: run-journey.sh SOURCE JOURNEY_OUTPUT VERIFIED_CARGO_HOME' >&2; exit 2; }
src=$(realpath "$1")
out=$(realpath "$2")
export CARGO_HOME="$(realpath "$3")"
export CARGO_TARGET_DIR="$out/target" PTDS_CONNECT_TEST_ROOT="$out/service"
export CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_DEV_DEBUG=0
test ! -e "$CARGO_TARGET_DIR" && test ! -e "$PTDS_CONNECT_TEST_ROOT" || { echo 'target or service output already exists' >&2; exit 2; }
test "$(rustc -V | cut -d' ' -f2)" = 1.99.1
test "$(cargo -V | cut -d' ' -f2)" = 1.99.1
cd "$src"
cargo test --locked --offline -p ptds-cli --features live-oura --test r02_oura_journey \
    m1::saved_inputs_query_cancel_duplicate_export_restore_reopen_and_next_window -- --exact
test -s "$PTDS_CONNECT_TEST_ROOT/m1-frontend-input.json"
sha256sum "$PTDS_CONNECT_TEST_ROOT/m1-frontend-input.json"
