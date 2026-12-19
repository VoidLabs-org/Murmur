// Regenerates packages/protocol-ts from crates/protocol.
// With --check it restores nothing and fails if the committed file was out of date.
import { spawnSync } from "node:child_process";
import { existsSync, readFileSync, rmSync } from "node:fs";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));
const output = fileURLToPath(new URL("../packages/protocol-ts/src/index.ts", import.meta.url));
const read = () =>
  existsSync(output) ? readFileSync(output, "utf8").replaceAll("\r\n", "\n") : "";

const before = read();
// ts-rs adds to an existing file, so a removed type would linger without this.
rmSync(output, { force: true });
const cargo = spawnSync("cargo", ["test", "--quiet", "-p", "murmur-protocol"], {
  cwd: root,
  stdio: "inherit",
});
if (cargo.status !== 0) process.exit(cargo.status ?? 1);

const after = read();
if (!after) {
  console.error("No TypeScript was generated. Check TS_RS_EXPORT_DIR in .cargo/config.toml.");
  process.exit(1);
}
if (process.argv.includes("--check") && after !== before) {
  console.error("packages/protocol-ts was out of date. Commit the regenerated file.");
  process.exit(1);
}
