#!/bin/bash
# run.sh <data folder> <image folder> <output folder> <config>...
# Runs each engine setup on every image and writes <output>/<config>.jsonl.
# The sandbox blocks the network. Microsoft's ONNX Runtime sends telemetry by default, so the
# variable turns that off as well.
set -eu
export ORT_DISABLE_TELEMETRY=1
offline=(sandbox-exec -p '(version 1)(allow default)(deny network*)')
data=$1 images=$2 out=$3; shift 3
mkdir -p "$out"
for kind in best fast; do mkdir -p "$data/$kind"; cp "$data/$kind.traineddata" "$data/$kind/eng.traineddata"; done
for config in "$@"; do
  case $config in
    paddle-mobile) command=("$data/target/release/paddle" "$data/pp-ocrv5_mobile_det.onnx" "$data/en_pp-ocrv5_mobile_rec.onnx" "$data/ppocrv5_en_dict.txt" 2 4000) ;;
    paddle-mobile-*) command=("$data/target/release/paddle" "$data/pp-ocrv5_mobile_det.onnx" "$data/en_pp-ocrv5_mobile_rec.onnx" "$data/ppocrv5_en_dict.txt" 2 "${config##*-}") ;;
    tess-*) IFS=- read -r _ kind mode <<<"$config"; command=("$data/target/release/tess" "$data/$kind" eng "$mode") ;;
  esac
  "${offline[@]}" "${command[@]}" "$images"/*.png >"$out/$config.jsonl" 2>/dev/null
  echo "$config: $(wc -l <"$out/$config.jsonl") images"
done
