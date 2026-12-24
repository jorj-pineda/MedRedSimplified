#!/bin/bash
# bench.sh <data folder> <image>...: time and peak memory of one new process for each image, best of three.
set -eu
data=$1; shift
export ORT_DISABLE_TELEMETRY=1
for image in "$@"; do
  for setup in "paddle 1 4000" "paddle 4 4000" "paddle 4 1600" "best" "fast"; do
    case $setup in
      paddle*) command=("$data/target/release/paddle" "$data/pp-ocrv5_mobile_det.onnx" "$data/en_pp-ocrv5_mobile_rec.onnx" "$data/ppocrv5_en_dict.txt" ${setup#paddle }) ;;
      *) command=("$data/target/release/tess" "$data/$setup" eng 6) ;;
    esac
    for _ in 1 2 3; do
      /usr/bin/time -l "${command[@]}" "$image" 2>&1 >/dev/null | awk '/ real /{r=$1; c=$3+$5} /peak memory/{m=$1} END{printf "%.2f %.2f %.0f\n", r, c, m/1e6}'
    done | sort -n | head -1 | awk -v n="$setup, $(basename "$image" .png)" '{print n": "$1" s, "$2" s of CPU, "$3" MB"}'
  done
done
