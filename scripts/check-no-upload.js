// Fails if a library or program contains the code that ONNX Runtime uses to send usage data. It also
// fails if the file does not contain ONNX Runtime at all, because then the check proves nothing.
//
//   node scripts/check-no-upload.js <file>...
//
// Microsoft's official builds of ONNX Runtime 1.31.0 fail this check on macOS and Windows. The build
// that scripts/fetch-ocr.py downloads passes. Do not search for the word "telemetry" instead,
// because that build still contains unused names with it.
import { readFileSync } from "node:fs";

const text = (value) => [Buffer.from(value), Buffer.from(value, "utf16le")];
const markers = {
  "the address that receives usage data": [
    ...text("events.data.microsoft.com"),
    ...text("OneCollector"),
  ],
  "Microsoft's upload library": [
    ...text("Microsoft12Applications6Events"), // As macOS writes Microsoft::Applications::Events
    ...text("@Events@Applications@Microsoft"), // As Windows writes it
  ],
  // On Windows, a system service uploads the events of every program that carries this ID:
  // 4f50731a-89cf-4782-b3e0-dce8c90476ba. The program itself needs no network code.
  "the ID that makes Windows upload events": [
    Buffer.from("1a73504fcf898247b3e0dce8c90476ba", "hex"),
  ],
  "a Windows library for web requests": [
    ...text("winhttp.dll"),
    ...text("WINHTTP.dll"),
    ...text("wininet.dll"),
    ...text("WININET.dll"),
    ...text("__imp_WinHttp"),
    ...text("__imp_Internet"),
  ],
};

// An error message from the part of ONNX Runtime that loads models.
const proof = "Failed to load model because protobuf parsing failed";

const files = process.argv.slice(2);
if (files.length === 0) throw new Error("Name at least one file to check");

for (const file of files) {
  const content = readFileSync(file);
  const found = Object.keys(markers).filter((name) =>
    markers[name].some((marker) => content.includes(marker)),
  );
  if (!content.includes(proof)) {
    console.error(`${file} does not contain ONNX Runtime`);
    process.exitCode = 1;
  } else if (found.length > 0) {
    console.error(`${file} contains ${found.join(", and ")}`);
    process.exitCode = 1;
  } else {
    console.log(
      `${file} (${content.length} bytes) contains ONNX Runtime, without its upload code`,
    );
  }
}
