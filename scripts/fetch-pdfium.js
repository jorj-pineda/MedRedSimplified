// Downloads the pinned PDFium library into src-tauri/pdfium/ and checks it before use.
// To update: change the release and both checksums, and match the pdfium feature in
// src-tauri/crates/extraction/Cargo.toml.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  existsSync,
  mkdirSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const release = "chromium/8179";
const builds = {
  "darwin-arm64": {
    file: "pdfium-mac-arm64.tgz",
    library: "lib/libpdfium.dylib",
    sha256: "44b7c6f55dd33454d0909728bd0adf6c86a8e141b36f07a6b6f50e228e1dfb46",
  },
  "win32-x64": {
    file: "pdfium-win-x64.tgz",
    library: "bin/pdfium.dll",
    sha256: "836a77c9053f624839c66010cddea7b675628a36b8831d2330178bb169d241b6",
  },
};

const build = builds[`${process.platform}-${process.arch}`];
if (!build)
  throw new Error(`No PDFium build for ${process.platform}-${process.arch}`);

const folder = join(
  dirname(fileURLToPath(import.meta.url)),
  "../src-tauri/pdfium",
);
const stamp = join(folder, "sha256.txt");
if (
  existsSync(join(folder, build.library)) &&
  existsSync(stamp) &&
  readFileSync(stamp, "utf8") === build.sha256
) {
  console.log(`PDFium ${release} is already in place`);
  process.exit(0);
}

const url = `https://github.com/bblanchon/pdfium-binaries/releases/download/${release}/${build.file}`;
const response = await fetch(url);
if (!response.ok) throw new Error(`${url} returned ${response.status}`);
const archive = Buffer.from(await response.arrayBuffer());

const sha256 = createHash("sha256").update(archive).digest("hex");
if (sha256 !== build.sha256) {
  throw new Error(
    `${build.file} has checksum ${sha256}, expected ${build.sha256}`,
  );
}

rmSync(folder, { recursive: true, force: true });
mkdirSync(folder, { recursive: true });
// Both macOS and Windows include tar. A relative path avoids drive letters, which some versions misread.
execFileSync("tar", ["-xzf", "-"], { cwd: folder, input: archive });
writeFileSync(stamp, build.sha256);
console.log(`Installed PDFium ${release}`);
