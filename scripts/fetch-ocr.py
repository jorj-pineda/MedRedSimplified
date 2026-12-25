# /// script
# requires-python = ">=3.10"
# ///
"""Download the pinned OCR models and ONNX Runtime library into src-tauri/ocr-files/.

Run from any folder: uv run scripts/fetch-ocr.py

Every download is checked before it is installed, and every installed file is checked again on each
run. docs/ocr.md records the license of each file.

This script is in Python because the ONNX Runtime archive is raw LZMA2 data, which Node cannot unpack.

Do not replace the library with Microsoft's official build, because that one sends usage data.
scripts/check-no-upload.js looks for the code that does it. To update the library, take the address
and checksum from build/download/dist.tsv in the `ort-sys` crate that Cargo.lock names.
"""

import hashlib
import io
import lzma
import platform
import sys
import tarfile
import urllib.request
from pathlib import Path

FOLDER = Path(__file__).resolve().parent.parent / "src-tauri" / "ocr-files"

MODELS = "https://github.com/GreatV/oar-ocr/releases/download/v0.3.0/"
FILES = {
    "find-text.onnx": (MODELS + "pp-ocrv5_mobile_det.onnx", "1eb7b4f7ab657ebd1c66d5f79bca7497f29768a2e3c15e52daecbba1a8e4a039"),
    "read-text.onnx": (MODELS + "en_pp-ocrv5_mobile_rec.onnx", "8307465d3c9ef2ba4055c3bd0be55aafe11f518630212b7598b70ccb376028ac"),
    "characters.txt": (MODELS + "ppocrv5_en_dict.txt", "e025a66d31f327ba0c232e03f407ae8d105e1e709e7ccb3f408aa778c24e70d6"),
}

# ONNX Runtime 1.31.0, built by the `ort` project without telemetry.
RUNTIME = "https://cdn.pyke.io/0/pyke:ort-rs/ms@1.31.0/"
# The first checksum is for the archive, and the second one for the library inside it.
LIBRARIES = {
    ("Darwin", "arm64"): ("libonnxruntime.a", RUNTIME + "aarch64-apple-darwin+coreml.tar.lzma2", "4033efca0e6c1606bd2ec3870d4cb19d0dba0ad0160dbfb616e66cae969ed68c", "8a9d7b9ce57feaa0456df9b5c158c4c0ff948925edb58f523126a3bf27136641"),
    ("Windows", "AMD64"): ("onnxruntime.lib", RUNTIME + "x86_64-pc-windows-msvc+directml.tar.lzma2", "f99aaef23f12986abb05924c944d8433521263ad756b462df762a5a982c98405", "62264c006c6071c95d0a2a08e50082015f8da1dfa2de08a8909086c6f76d0a47"),
}


def checksum(data):
    return hashlib.sha256(data).hexdigest()


def download(url, sha256):
    # Some servers refuse Python's default name.
    request = urllib.request.Request(url, headers={"User-Agent": "Mozilla/5.0"})
    with urllib.request.urlopen(request, timeout=60) as response:
        data = response.read()
    if checksum(data) != sha256:
        sys.exit(f"{url} has checksum {checksum(data)}, expected {sha256}")
    return data


def unpack(archive, name):
    """Take one file out of a tar archive that is compressed as a raw LZMA2 stream."""
    filters = [{"id": lzma.FILTER_LZMA2, "dict_size": 128 * 1024 * 1024}]
    tar = lzma.decompress(archive, format=lzma.FORMAT_RAW, filters=filters)
    return tarfile.open(fileobj=io.BytesIO(tar)).extractfile(name).read()


def is_installed(name, sha256):
    """Whether the file is in place and nothing has changed it."""
    file = FOLDER / name
    return file.exists() and checksum(file.read_bytes()) == sha256


def install(name, data):
    (FOLDER / name).write_bytes(data)
    print(f"Installed {name}")


system = (platform.system(), platform.machine())
if system not in LIBRARIES:
    sys.exit(f"No ONNX Runtime build for {system}")
FOLDER.mkdir(parents=True, exist_ok=True)
for name, (url, sha256) in FILES.items():
    if not is_installed(name, sha256):
        install(name, download(url, sha256))

library, url, archive_sha256, library_sha256 = LIBRARIES[system]
if not is_installed(library, library_sha256):
    data = unpack(download(url, archive_sha256), library)
    if checksum(data) != library_sha256:
        sys.exit(f"{library} has checksum {checksum(data)}, expected {library_sha256}")
    install(library, data)
print("The OCR files are in place")
