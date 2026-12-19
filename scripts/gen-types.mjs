// Regenerates packages/protocol-ts from crates/protocol.
// With --check it changes nothing and fails if the committed types are out of date.
import { spawnSync } from "node:child_process";
import { existsSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const path = (relative) => fileURLToPath(new URL(`../${relative}`, import.meta.url));
const read = (file) => readFileSync(file, "utf8").replaceAll("\r\n", "\n");

const generated = path("target/protocol-ts/index.ts"); // Set in .cargo/config.toml.
const committed = path("packages/protocol-ts/src/index.ts");

// Without this, a run that generates nothing would pass off the previous output as new.
rmSync(generated, { force: true });
const cargo = spawnSync("cargo", ["test", "--quiet", "-p", "murmur-protocol"], {
  cwd: path("."),
  stdio: "inherit",
});
if (cargo.error) console.error(`Cannot run cargo: ${cargo.error.message}`);
if (cargo.status !== 0) process.exit(cargo.status ?? 1);

const types = read(generated);
if (!process.argv.includes("--check")) {
  writeFileSync(committed, types);
} else if (!existsSync(committed) || read(committed) !== types) {
  console.error("packages/protocol-ts is out of date. Run `just gen-types` and commit the result.");
  process.exit(1);
}
