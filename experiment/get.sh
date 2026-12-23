#!/bin/bash
# get.sh <repo> <file>: download one model and check it against the checksum that Hugging Face lists.
set -e
cd "$(dirname "$0")/models"
want=$(curl -sf "https://huggingface.co/api/models/$1/tree/main" | python3 -c "import json,sys;print([f['lfs']['oid'] for f in json.load(sys.stdin) if f['path']==sys.argv[1]][0])" "$2")
curl -sfL -C - -o "$2" "https://huggingface.co/$1/resolve/main/$2"
got=$(shasum -a 256 "$2" | cut -d' ' -f1)
[ "$want" = "$got" ] && echo "$2 checksum ok" || { echo "$2 BAD checksum"; exit 1; }
