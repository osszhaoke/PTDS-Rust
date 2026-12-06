#!/bin/sh
# Validate the real Store test output on the shared desktop components.
set -eu
test "$#" -eq 3 || { echo 'usage: run-components.sh SOURCE JOURNEY_OUTPUT SEEDED_NPM_CACHE' >&2; exit 2; }
src=$(realpath "$1")
out=$(realpath "$2")
cache=$(realpath "$3")
test -s "$out/service/m1-frontend-input.json"
test "$(node --version)" = v24.22.3
test "$(npm --version)" = 11.19.1
test "$(sha256sum "$src/desktop/tests/load-service.mjs" | cut -d' ' -f1)" = 2b436d0e960f5e5ff1f3f0d26617b37c25d82a7724f8efa1e28cda52622594f5
test ! -e "$out/load-service.mjs"
mkdir "$out/ui" "$out/compiled" "$out/missing-dto"
cp -R "$src/desktop/src" "$src/desktop/tests" "$out/ui/"
cp "$src/desktop/package.json" "$src/desktop/package-lock.json" "$out/ui/"
(
    cd "$out/ui"
    npm ci --offline --ignore-scripts --no-audit --no-fund --cache "$cache"
    test "$(node_modules/.bin/tsc --version)" = 'Version 5.9.3'
    node_modules/.bin/tsc --strict --target ES2022 --module ESNext --moduleResolution Bundler \
        --lib ES2022,DOM --outDir "$out/compiled" --rootDir . tests/connect.test.ts tests/connect-display.test.ts
)
cp "$src/desktop/package.json" "$out/compiled/"
cp "$src/desktop/tests/load-service.mjs" "$out/load-service.mjs"
suite="$out/compiled/tests/connect.test.js"
for locale in zh_CN en_US; do
    env -u LC_ALL LANG="$locale.UTF-8" node "$out/compiled/tests/connect-display.test.js" > "$out/display-$locale.log" 2>&1
    env -u LC_ALL LANG="$locale.UTF-8" node --import "$out/load-service.mjs" "$suite" > "$out/full-$locale.log" 2>&1
    grep -F 'M1_SERVICE_TO_SHARED_FRONTEND_PASS:' "$out/full-$locale.log"
    grep -F 'HEALTH7_FRONTEND_PASS:' "$out/full-$locale.log"
    cat "$out/display-$locale.log"
done
negative() {
    label=$1
    message=$2
    shift 2
    status=0
    env -u LC_ALL LANG=zh_CN.UTF-8 "$@" > "$out/$label.log" 2>&1 || status=$?
    if [ "$status" -ne 1 ] || ! grep -Fq "$message" "$out/$label.log"; then
        cat "$out/$label.log" >&2
        echo "$label: unexpected result (exit $status)" >&2
        exit 1
    fi
    echo "$label: rejected (exit $status, $message)"
}
negative no-import 'service journey must provide exact persisted DTOs' node "$suite"
negative missing-loader ERR_MODULE_NOT_FOUND node --import "$out/missing-loader.mjs" "$suite"
cp "$out/load-service.mjs" "$out/missing-dto/load-service.mjs"
negative missing-dto ENOENT node --import "$out/missing-dto/load-service.mjs" "$suite"
grep -Fq 'service/m1-frontend-input.json' "$out/missing-dto.log"
sha256sum "$out/service/m1-frontend-input.json"
