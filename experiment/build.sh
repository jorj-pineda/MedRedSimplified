#!/bin/bash
# build.sh <folder>: build both programs from the files that get.sh downloaded.
set -eu
data=$(cd "$1" && pwd)
cd "$(dirname "$0")"
export TESSERACT_RS_LEPTONICA_SRC=$data/leptonica.zip TESSERACT_RS_TESSERACT_SRC=$data/tesseract.zip
export TESSERACT_RS_SKIP_TESSDATA=1 TESSERACT_RS_CACHE_DIR=$data/cache
export ORT_LIB_PATH=$data/onnxruntime/lib ORT_PREFER_DYNAMIC_LINK=1
export CARGO_TARGET_DIR=$data/target RUSTFLAGS="-C link-arg=-Wl,-rpath,$data/onnxruntime/lib"
export CMAKE_BUILD_PARALLEL_LEVEL=3
cargo build --release -j 3
