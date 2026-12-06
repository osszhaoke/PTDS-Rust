#!/bin/sh
# Linux x86_64 local-only execution with only prepared toolchains, a positive source projection and new output.
set -eu
test "$#" -eq 7 || { echo 'usage: run-isolated.sh SOURCE VERIFIED_CARGO_HOME SEEDED_NPM_CACHE EMPTY_OUTPUT RUST_PREFIX CMAKE_PREFIX NODE_PREFIX' >&2; exit 2; }
pack=$(dirname "$(realpath "$0")")
src=$(realpath "$1")
cargo_home=$(realpath "$2")
cache=$(realpath "$3")
out=$(realpath "$4")
rust=$(realpath "$5")
cmake=$(realpath "$6")
node=$(realpath "$7")
test -z "$(ls -A "$out")" || { echo 'output must be empty' >&2; exit 2; }
exec bwrap --die-with-parent --new-session --unshare-all --cap-drop ALL --clearenv \
    --ro-bind /usr /usr --symlink usr/bin /bin --symlink usr/sbin /sbin --symlink usr/lib /lib --symlink usr/lib64 /lib64 \
    --dir /etc --ro-bind /etc/ld.so.cache /etc/ld.so.cache --ro-bind /etc/alternatives /etc/alternatives \
    --proc /proc --dev /dev --tmpfs /tmp --ro-bind "$src" /src --ro-bind "$pack" /recipe \
    --ro-bind "$rust" /toolchain --ro-bind "$cmake" /cmake --ro-bind "$node" /runtime \
    --bind "$cargo_home" /cargo --bind "$cache" /cache --bind "$out" /work \
    --setenv PATH /toolchain/bin:/cmake/bin:/runtime/bin:/usr/bin:/bin --setenv HOME /tmp \
    --setenv LANG C.UTF-8 --setenv CARGO_BUILD_JOBS 2 --setenv NPM_CONFIG_UPDATE_NOTIFIER false \
    --chdir /src /bin/sh -ec 'sh /recipe/run-journey.sh /src /work /cargo && sh /recipe/run-components.sh /src /work /cache'
