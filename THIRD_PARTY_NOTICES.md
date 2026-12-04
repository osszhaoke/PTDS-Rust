# Third-party materials

The root LICENSE covers PTDS-owned code that PTDS has the right to license. The following materials retain their own terms. Keep the corresponding notices with any redistributed copy.

| Included material | Attribution and terms |
| --- | --- |
| Restricted terminology tables and examples | LOINC is copyright Regenstrief Institute, Inc. and the LOINC Committee. UCUM has its own license. Keep the short attribution, full LOINC license and UCUM license in `crates/ptds-medical-normalization/resources/licenses/`. The resource basis and terminology table identify the versions used. |
| GB18030 lookup tables | The two files in `resources/gb18030-*-v1.bin` were generated from CPython's GB18030 codec. Keep `reference/licenses/Python-PSF-LICENSE.txt` with these tables. The generator is `tools/generate_codec.py`. |
| Database, encryption and connector libraries | `licenses/OURA_ADAPTER_NOTICES.md` preserves upstream attribution including rusqlite, libsqlite3-sys and SQLCipher. The locked SQLCipher source also contains nested SQLCipher and LibTomCrypt notices. |
| Rust build inputs | `Cargo.lock` pins the registry archives. `inputs/public-dependencies.json` records original checksums and available license metadata. Binary notices follow the exact target and features built. |
| Desktop compiler | `desktop/package-lock.json` pins Microsoft TypeScript 5.9.3 under Apache-2.0. It is a development tool. A redistributed compiler must retain its original notices. |
| Experimental OCR | Mac uses Apple Vision, CoreGraphics and ImageIO supplied by the operating system. Linux uses the distribution's local Tesseract engine (Apache-2.0) and English traineddata. External engine and model distribution requires its own notice inventory. |

For each executable, save the successful Cargo JSON build log and use the checked registry archives to collect upstream texts. Keep the resulting directory with that binary. Check separately packaged helpers, models, operating-system libraries and other external resources against the actual application inventory. The lockfile covers multiple targets.

```sh
python3 tools/collect-cargo-notices.py mac-build.jsonl \
  --binary ptds-desktop --cache "$REGISTRY_ARCHIVES" --output "$NEW_NOTICES_DIR"
```

Complete LOINC tables, the upstream UCUM XML distribution, OCR models and vendor software are separate inputs. This tree does not grant a right to redistribute them, a vendor service, or anyone's records. The historical Oura notice records the limits of its original review.
