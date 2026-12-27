// Writes src-tauri/licenses.txt, which ships with the app. It holds the license of everything that is
// in the app, on both platforms. With --check, it only compares the file.
import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const output = join(root, "src-tauri/licenses.txt");
const targets = ["aarch64-apple-darwin", "x86_64-pc-windows-msvc"];

// Texts in scripts/licenses/ for packages that leave out a license, or that contain the work of others.
// Look at the package again before you change a version here.
const added = {
  "alloc-stdlib@0.3.0": ["alloc-stdlib.txt"],
  "block2@0.6.2": ["objc2.txt"],
  "llama-cpp-sys-2@0.1.161": ["llama.cpp-parts.txt"],
  "objc2@0.6.5": ["objc2.txt"],
  "objc2-encode@4.1.0": ["objc2.txt"],
  "objc2-foundation@0.3.2": ["objc2.txt"],
  "selectors@0.41.0": ["MPL-2.0.txt"],
  "webview2-com@0.39.1": ["webview2-com.txt"],
  "webview2-com-macros@0.8.1": ["webview2-com.txt"],
  // It also contains a library from Microsoft.
  "webview2-com-sys@0.39.1": ["webview2-com.txt", "webview2-loader.txt"],
};
// Folders with code that is not in the app, except for the first file.
const vendored = { "llama-cpp-sys-2": ["llama.cpp/LICENSE", "llama.cpp/"] };

function read(...path) {
  const text = readFileSync(join(...path), "utf8").replaceAll("\r\n", "\n");
  return text.replace(/[ \t]+$/gm, "").trim();
}

// Also looks in the folders of the package, because it can contain the work of others.
function licenseFiles(folder, skipped = []) {
  const isLicense = /^(licen[sc]e|copying|copyright|notice|unlicense)/i;
  const files = readdirSync(folder, { recursive: true, withFileTypes: true });
  return files
    .filter((file) => file.isFile() && isLicense.test(file.name))
    .map((file) => relative(folder, join(file.parentPath, file.name)))
    .map((file) => file.replaceAll("\\", "/"))
    .filter((file) => !/\.(rs|spdx)$/.test(file))
    .filter((file) => !skipped.some((start) => file.startsWith(start)))
    .sort();
}

// The main license of a package, such as LICENSE, LICENSE-MIT or license-apache-2.0.
const mainLicense =
  /^(un)?licen[sc]e([-_.](mit|apache|apache-2\.0|bsd|zlib|unlicense|0bsd|cc0|mit-0))*(\.md|\.txt)?$/i;

// The Rust packages in the app, without those that only build or test it.
function rustPackages() {
  const found = new Map();
  for (const target of targets) {
    const args = ["metadata", "--format-version=1", "--locked"];
    const options = { cwd: join(root, "src-tauri"), maxBuffer: 2 ** 28 };
    const metadata = JSON.parse(
      execFileSync("cargo", [...args, "--filter-platform", target], options),
    );
    const packages = new Map(metadata.packages.map((pkg) => [pkg.id, pkg]));
    const nodes = new Map(
      metadata.resolve.nodes.map((node) => [node.id, node]),
    );
    const app = metadata.packages.find(
      (pkg) => pkg.name === "medred-simplified",
    );
    const next = [app.id];
    const seen = new Set(next);
    while (next.length > 0) {
      const id = next.pop();
      for (const { pkg, dep_kinds } of nodes.get(id).deps) {
        const isShipped = dep_kinds.some(({ kind }) => kind === null);
        if (isShipped && !seen.has(pkg)) {
          seen.add(pkg);
          next.push(pkg);
        }
      }
      found.set(id, packages.get(id));
    }
  }
  const all = [...found.values()];
  if (all.some((pkg) => pkg.name === "ocr")) {
    throw new Error(
      "Add the licenses of ONNX Runtime and the OCR models first",
    );
  }
  return all
    .filter((pkg) => pkg.source !== null)
    .map((pkg) => ({
      name: pkg.name,
      version: pkg.version,
      license: pkg.license,
      source: `https://crates.io/crates/${pkg.name}/${pkg.version}`,
      folder: dirname(pkg.manifest_path),
    }));
}

function npmPackages() {
  const { packages } = JSON.parse(read(root, "package-lock.json"));
  return Object.entries(packages)
    .filter(([path, pkg]) => path && !pkg.dev)
    .map(([path, { version, license }]) => {
      const name = path.split("node_modules/").at(-1);
      const source = `https://www.npmjs.com/package/${name}/v/${version}`;
      return { name, version, license, source, folder: join(root, path) };
    });
}

function offersApache(license) {
  return license.split(/ OR |\s*\/\s*/).includes("Apache-2.0");
}

const apache = read(root, "LICENSE");
// Each text, with the names of everything that uses it.
const texts = new Map([
  [apache, ["MedRed Simplified", "Rust standard library"]],
]);
function add(text, name) {
  if (!texts.has(text)) texts.set(text, []);
  if (!texts.get(text).includes(name)) texts.get(text).push(name);
}

const unused = new Set(Object.keys(added));
const packages = [...rustPackages(), ...npmPackages()];
for (const pkg of packages) {
  const { name, version, license, source, folder } = pkg;
  const label = `${name} ${version} (${license}), ${source}`;
  const extra = added[`${name}@${version}`] ?? [];
  unused.delete(`${name}@${version}`);
  const [other, ...skipped] = vendored[name] ?? [];
  let files = licenseFiles(folder, skipped);
  if (offersApache(license)) {
    add(apache, label);
    files = files.filter((file) => !mainLicense.test(file));
  } else if (files.length + extra.length === 0) {
    throw new Error(`${name} ${version} has no license text. Add one.`);
  }
  if (other) files.push(other);
  for (const file of files) add(read(folder, file), label);
  for (const file of extra) add(read(root, "scripts/licenses", file), label);
}
if (unused.size > 0) {
  throw new Error(`Not in the app any more: ${[...unused].join(", ")}`);
}

// The build puts a few lines of these into the frontend, although they are only build tools.
const tools = join(root, "node_modules");
const [vite] = read(tools, "vite/LICENSE.md").split("# Licenses of bundled");
if (!vite.includes("Copyright")) throw new Error("Vite moved its license");
add(vite.trim(), "Vite (MIT), https://github.com/vitejs/vite");
const rolldown = "Rolldown (MIT), https://github.com/rolldown/rolldown";
add(read(tools, "rolldown/LICENSE"), rolldown);
const esbuild = "esbuild (MIT), in Rolldown, https://github.com/evanw/esbuild";
add(read(root, "scripts/licenses/esbuild.txt"), esbuild);

const pdfium = join(root, "src-tauri/pdfium");
add(read(pdfium, "LICENSE"), "PDFium, the binary build");
for (const file of readdirSync(join(pdfium, "licenses")).sort()) {
  add(read(pdfium, "licenses", file), `PDFium: ${file.replace(/\..*/, "")}`);
}

const line = "=".repeat(80);
const sections = [...texts].map(([text, names]) => {
  const sorted = names.sort((a, b) => (a < b ? -1 : 1));
  return `${line}\n${sorted.map((name) => `* ${name}`).join("\n")}\n${line}\n\n${text}\n`;
});
sections.sort((a, b) => (a < b ? -1 : 1));
const result = `MedRed Simplified and the software that it contains, with their licenses.

A package that offers several licenses, one of them Apache-2.0, is used under Apache-2.0.
The addresses lead to the source code of each package.

${sections.join("\n")}`;

if (!process.argv.includes("--check")) {
  writeFileSync(output, result);
  console.log(`Wrote ${texts.size} licenses`);
} else if (!existsSync(output) || read(output) !== result.trim()) {
  console.error("licenses.txt is out of date. Run node scripts/licenses.js");
  process.exit(1);
} else {
  console.log("licenses.txt is up to date");
}
