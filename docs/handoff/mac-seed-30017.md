# Build30017 resource seed for Apple Silicon

Authenticated release retrieval uses the private repository `osszhaoke/PTDS-Rust`, draft release 468379126, asset 829136165. Download the asset through the existing repository connection. Extract with macOS ditto to preserve the signed bundle. Keep the ZIP for verification.

Run from the checkout with Python 3.11 or later:

```sh
python3 tools/build-preview-macos-30017.py --seed-zip "$ZIP" --seed-app "$APP" --verify-only
```

For a fresh build, replace `--verify-only` with `-- --output "$NEW_OUTPUT" --tsc "$PINNED_TSC" --cargo "$PINNED_CARGO" --build-number "$BUILD_NUMBER"`. The wrapper pins the ZIP and the two-entry manifest, verifies the signed app, compares both resources and the main executable to the archive, then passes the seed binding to the existing builder. Signing uses the authorized Mac identity. Personal data and private signing keys stay local.

This binding is for the normal build path. The historical warm receipt pins the full C03 manifest. Keep its separate input contract and capacity guards until an independently verified compatible reference is available. The archived C03 release and its historical evidence retain their own custody.
