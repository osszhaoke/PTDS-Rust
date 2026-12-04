# Replay the 13H Linux experimental OCR check

Use the private source archive bound in the adjacent index. Match its SHA-256 and the extracted files to the private manifest. Use the three existing PNGs and expected.json under fixtures/ in the pinned CW01_R02_OCR_REPLAY.zip. The tests require a writable evidence directory, a disposable Chromium profile, and read-only input mounts.

1. Mount the verified source root at /input. With TypeScript 5.9.3 run the following command. Copy /input/desktop/index.html and /input/desktop/src/styles.css to /assets. The index gives the resulting asset digest.

       node /typescript/bin/tsc -p /input/desktop/tsconfig.json --outDir /assets

2. Use Rust 1.99.1 with the two locked serde libraries named in the index and their dependencies from the 11H CLI build. Mount its debug/deps directory at /deps and the included recognize.rs at /driver.rs. The recorded rustc command in commands.json builds /out/recognize. The two product modules are loaded directly from /input. The driver reads the framed binary pixels from stdin and returns the product reader's JSON on stdout.

3. For the browser run, map the built frontend, the three fixture PNGs and expected.json, the built driver, ui.py, and the fresh evidence directory to /assets, /fixtures, /recognize, /check.py, and /proof respectively. Put the app.security.csp string from crates/ptds-desktop/tauri.conf.json in /policy.txt. Use an isolated network namespace, Python with Playwright, Chromium, strace, the system Tesseract binary and English traineddata. Run the following command inside the namespace.

       python3 -B /check.py

The browser loads the source export's index.html and main.js, clicks Sources → Files → Import → Report OCR (experimental), and uses the file input. The harness supplies an in-memory host state and a transport for report_ocr_pixels. The pixel handler forwards browser output to the Rust reader. Only the assertions use the expected fixture text. Successful execve records identify each Tesseract process. The receipt records line bounds, preview disposal, browser storage, and all host commands. Run inside an empty profile without a product Store attached.

The full Linux desktop build has its own recorded command, prerequisite probes and Cargo failure. The native Tauri window, its registered IPC handler and the Mac Vision app each require their own execution evidence.
