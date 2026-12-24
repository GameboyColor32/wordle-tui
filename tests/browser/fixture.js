import { mkdtempSync, writeFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { spawn } from "node:child_process";

const root = mkdtempSync(join(tmpdir(), "quackword-test-"));
const date = new Date().toISOString().slice(0, 10);
writeFileSync(join(root, date + ".json"), JSON.stringify({ date, solution: "APPLE", offline: true }));
const server = spawn(process.env.WORDLE_BINARY || "target/debug/wordle-play", ["web"], {
  cwd: "../..", stdio: "inherit",
  env: {
    ...process.env, WORDLE_OFFLINE: "1", WORDLE_DATA_DIR: root, WORDLE_PUZZLE_DIR: root,
    WORDLE_ORIGIN: "http://127.0.0.1:18282", WORDLE_BIND: "127.0.0.1:18282"
  }
});
process.on("SIGTERM", () => server.kill("SIGTERM"));
process.on("SIGINT", () => server.kill("SIGINT"));
server.on("exit", code => {
  rmSync(root, { force: true, recursive: true });
  process.exitCode = code || 0;
});
