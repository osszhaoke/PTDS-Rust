#!/bin/sh
# Pinned local B0 build. No downloads, optional codecs, training or network support.
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)
cmake="$root/.tooling/r02-ocr/venv/lib/python3.13/site-packages/cmake/data/bin/cmake"
src="$root/.tooling/r02-ocr/native-src"
build="$root/target/r02-native"
prefix="$build/install"
sdk=/Applications/Xcode.app/Contents/Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX27.2.sdk
# SDK's canonical path is captured in the command binding; actual SDK may use versionless dir.
if [ ! -d "$sdk" ]; then sdk=/Applications/Xcode.app/Contents/Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk; fi
"$cmake" -S "$src/leptonica-1.87.0" -B "$build/leptonica" -G 'Unix Makefiles' -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX="$prefix" -DCMAKE_OSX_SYSROOT="$sdk" -DCMAKE_OSX_ARCHITECTURES=arm64 -DCMAKE_C_COMPILER=/usr/bin/cc -DCMAKE_MAKE_PROGRAM=/usr/bin/make -DBUILD_SHARED_LIBS=OFF -DBUILD_PROG=OFF -DSW_BUILD=OFF -DSYM_LINK=OFF -DENABLE_ZLIB=OFF -DENABLE_PNG=OFF -DENABLE_GIF=OFF -DENABLE_JPEG=OFF -DENABLE_TIFF=OFF -DENABLE_WEBP=OFF -DENABLE_OPENJPEG=OFF -DCMAKE_DISABLE_FIND_PACKAGE_PkgConfig=TRUE -DCMAKE_FIND_USE_PACKAGE_REGISTRY=OFF -DCMAKE_FIND_USE_SYSTEM_PACKAGE_REGISTRY=OFF
"$cmake" --build "$build/leptonica" --parallel 1
"$cmake" --install "$build/leptonica"
"$cmake" -S "$src/tesseract-7e548e6eff172f38f97664afe7f7ce40db36c8d6" -B "$build/tesseract" -G 'Unix Makefiles' -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX="$prefix" -DCMAKE_PREFIX_PATH="$prefix" -DCMAKE_OSX_SYSROOT="$sdk" -DCMAKE_OSX_ARCHITECTURES=arm64 -DCMAKE_C_COMPILER=/usr/bin/cc -DCMAKE_CXX_COMPILER=/usr/bin/c++ -DCMAKE_MAKE_PROGRAM=/usr/bin/make -DBUILD_SHARED_LIBS=OFF -DBUILD_TRAINING_TOOLS=OFF -DBUILD_TESTS=OFF -DOPENMP_BUILD=OFF -DGRAPHICS_DISABLED=ON -DDISABLED_LEGACY_ENGINE=ON -DDISABLE_TIFF=ON -DDISABLE_ARCHIVE=ON -DDISABLE_CURL=ON -DENABLE_CCACHE=OFF -DENABLE_NINJA_POOL=OFF -DCMAKE_DISABLE_FIND_PACKAGE_PkgConfig=TRUE -DCMAKE_FIND_USE_PACKAGE_REGISTRY=OFF -DCMAKE_FIND_USE_SYSTEM_PACKAGE_REGISTRY=OFF
"$cmake" --build "$build/tesseract" --parallel 1
"$cmake" --install "$build/tesseract"
