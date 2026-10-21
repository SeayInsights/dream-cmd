// Runs one Dream Studio TEST-CHECK target for this project and exits 0 only if the named test ran and passed.
//
//   node scripts/run-test-check.mjs "<file>[::<test name>]"
//
// <file> is a Vitest file (src/**/*.test.ts|tsx) or a Rust integration test (src-tauri/tests/*.rs).
// A missing name runs the whole file. A name that matches no test is a FAILURE, not a pass:
// "0 tests ran" must never read as green.
import { spawnSync } from "node:child_process";
import { existsSync } from "node:fs";
import { basename } from "node:path";

const target = process.argv.slice(2).join(" ").trim();
if (!target) {
  console.error("usage: node scripts/run-test-check.mjs \"<file>[::<test name>]\"");
  process.exit(2);
}

const sep = target.indexOf("::");
const file = (sep === -1 ? target : target.slice(0, sep)).trim();
const name = sep === -1 ? "" : target.slice(sep + 2).trim();

if (!existsSync(file)) {
  console.error(`TEST-CHECK file does not exist: ${file}`);
  process.exit(2);
}

function run(command, args) {
  const result = spawnSync(command, args, { encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] });
  const output = `${result.stdout ?? ""}${result.stderr ?? ""}`;
  process.stdout.write(output);
  return { code: result.status ?? 1, output };
}

if (/\.rs$/.test(file)) {
  const stem = basename(file, ".rs");
  const args = ["test", "--manifest-path", "src-tauri/Cargo.toml", "--test", stem];
  if (name) args.push(name, "--", "--exact");
  const { code, output } = run("cargo", args);
  if (code !== 0) process.exit(code);
  if (name && !new RegExp(`^test ${name} \\.\\.\\. ok$`, "m").test(output)) {
    console.error(`no passing test named ${name} in ${file}`);
    process.exit(1);
  }
  if (!/test result: ok\. [1-9]\d* passed/.test(output)) {
    console.error(`no test passed in ${file}`);
    process.exit(1);
  }
  process.exit(0);
}

if (/\.test\.tsx?$/.test(file)) {
  const escaped = name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const args = ["node_modules/vitest/vitest.mjs", "run", file, "--reporter=verbose"];
  if (name) args.push("-t", escaped);
  const { code, output } = run(process.execPath, args);
  if (code !== 0) process.exit(code);
  if (!/Tests\s+[^\n]*\b[1-9]\d* passed/.test(output)) {
    console.error(`no test passed in ${file}${name ? ` matching "${name}"` : ""}`);
    process.exit(1);
  }
  process.exit(0);
}

console.error(`unsupported TEST-CHECK file type: ${file}`);
process.exit(2);
