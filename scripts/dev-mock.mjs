// Run sarvam-mock (a fake Sarvam API from sarvam-sdk) and `tauri dev` together, pointing the app at the mock.
//   pnpm dev:mock          # both
//   pnpm mock              # the mock alone
// Uses SARVAM_API_KEY=dev unless one is already set. Ctrl+C stops both.
// The mock comes from ../sarvam-sdk when linked (scripts/link-local.ps1), otherwise it is installed once
// from the sarvam-sdk tag in Cargo.toml into target/tools.
import { spawn, spawnSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";

const root = join(import.meta.dirname, "..");
const port = process.env.SARVAM_MOCK_PORT ?? "8787";
const env = {
  ...process.env,
  SARVAM_BASE_URL: `http://127.0.0.1:${port}`,
  SARVAM_API_KEY: process.env.SARVAM_API_KEY ?? "dev",
};
const shell = process.platform === "win32";
const exe = process.platform === "win32" ? "sarvam-mock.exe" : "sarvam-mock";

function mockCommand() {
  const links = join(root, ".local-links");
  const sdk = existsSync(links) && /^sdk=(.+)$/m.exec(readFileSync(links, "utf8"))?.[1].trim();
  if (sdk) return ["cargo", ["run", "--manifest-path", join(sdk, "Cargo.toml"), "-p", "sarvam-mock", "--", "--port", port]];
  const tag = /sarvam-sdk", tag = "(v[^"]+)"/.exec(readFileSync(join(root, "Cargo.toml"), "utf8"))?.[1];
  const tools = join(root, "target", "tools");
  const bin = join(tools, "bin", exe);
  const stamp = join(tools, `sarvam-mock-${tag}`);
  if (!existsSync(bin) || !existsSync(stamp)) {
    const r = spawnSync(
      "cargo",
      ["install", "--git", "https://github.com/soorajshaji/sarvam-sdk", "--tag", tag, "--root", tools, "--locked", "--force", "sarvam-mock"],
      { stdio: "inherit", shell },
    );
    if (r.status !== 0) process.exit(r.status ?? 1);
    spawnSync(process.execPath, ["-e", `require("fs").writeFileSync(${JSON.stringify(stamp)}, "")`]);
  }
  return [bin, ["--port", port]];
}

const [cmd, args] = mockCommand();
const children = [spawn(cmd, args, { stdio: "inherit", env, shell })];
if (!process.argv.includes("--mock-only")) children.push(spawn("pnpm", ["tauri", "dev"], { stdio: "inherit", env, shell }));

const stopAll = () => {
  for (const c of children) {
    if (!c.killed) c.kill();
  }
};
for (const c of children) {
  c.on("exit", (code) => {
    stopAll();
    process.exit(code ?? 0);
  });
}
process.on("SIGINT", stopAll);
process.on("SIGTERM", stopAll);
