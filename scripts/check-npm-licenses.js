// Fails when an npm package that ships in the app has a license we have not approved.
import { readFileSync } from "node:fs";

const allowed = new Set([
  "0BSD",
  "Apache-2.0",
  "Apache-2.0 OR MIT",
  "BSD-2-Clause",
  "BSD-3-Clause",
  "ISC",
  "MIT",
]);

const lockfile = JSON.parse(readFileSync("package-lock.json", "utf8"));
const shipped = Object.entries(lockfile.packages).filter(
  ([path, pkg]) => path && !pkg.dev,
);
const rejected = shipped.filter(([, pkg]) => !allowed.has(pkg.license));

for (const [path, pkg] of rejected) {
  console.error(
    `${path}: license "${pkg.license ?? "missing"}" is not approved`,
  );
}
if (rejected.length > 0) process.exit(1);
console.log(`${shipped.length} shipped npm packages have approved licenses`);
