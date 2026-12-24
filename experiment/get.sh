#!/bin/bash
# get.sh <folder>: download the sources, runtime, and models into <folder>, and check each one.
set -eu
mkdir -p "$1" && cd "$1"
get() { # get <sha256> <file> <url>
  [ -f "$2" ] || curl -sfL -o "$2" "$3"
  echo "$1  $2" | shasum -a 256 -c - || { rm -f "$2"; exit 1; }
}
OAR=https://github.com/GreatV/oar-ocr/releases/download/v0.3.0
get 1eb7b4f7ab657ebd1c66d5f79bca7497f29768a2e3c15e52daecbba1a8e4a039 pp-ocrv5_mobile_det.onnx $OAR/pp-ocrv5_mobile_det.onnx
get 8307465d3c9ef2ba4055c3bd0be55aafe11f518630212b7598b70ccb376028ac en_pp-ocrv5_mobile_rec.onnx $OAR/en_pp-ocrv5_mobile_rec.onnx
get e025a66d31f327ba0c232e03f407ae8d105e1e709e7ccb3f408aa778c24e70d6 ppocrv5_en_dict.txt $OAR/ppocrv5_en_dict.txt
get 1031b36dd3bdaa8d976a6130d9cf2a05e9be320b93ae804f8427b91dc3432afc onnxruntime.tgz https://github.com/microsoft/onnxruntime/releases/download/v1.31.0/onnxruntime-osx-arm64-1.31.0.tgz
get 8280aed0782fe27257a68ea10fe7ef324ca0f8d85bd2fd145d1c2b560bcb66ba best.traineddata https://github.com/tesseract-ocr/tessdata_best/raw/4.1.0/eng.traineddata
get 7d4322bd2a7749724879683fc3912cb542f19906c83bcc1a52132556427170b2 fast.traineddata https://github.com/tesseract-ocr/tessdata_fast/raw/4.1.0/eng.traineddata
get 2cfb7ebe6036f3d017280fa9a000c9699ab28be8dff8be8e2e948e2c79917eda leptonica.zip https://github.com/DanBloomberg/leptonica/archive/refs/tags/1.87.0.zip
get bc073cfb7117c5ea29b4b41d57ec740b90aafd7b3f631f268904209fc999c394 tesseract.zip https://github.com/tesseract-ocr/tesseract/archive/refs/tags/5.5.5.zip
[ -d onnxruntime ] || { mkdir onnxruntime && tar xzf onnxruntime.tgz --strip-components 2 -C onnxruntime; }
