// The e2e suite's server: a temporary data directory with fixture archives, an
// administrator made by `stl-server create-admin`, and stl-server serving web/dist.
// Its address and the fixture folder reach the tests through the environment.
import { type ChildProcess, execFileSync, spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { ADMIN, MODELS, PASSWORD, zip } from "./fixtures";

const web = resolve(dirname(fileURLToPath(import.meta.url)), "..");

function serverProgram(): string {
  const exe = process.env.STL_SERVER ?? join(web, "..", "rust", "target", "debug", `stl-server${process.platform === "win32" ? ".exe" : ""}`);
  if (!existsSync(exe)) throw new Error(`${exe} not found: build it (cd rust && cargo build -p stl-server) or set STL_SERVER`);
  return exe;
}

function freePort(): Promise<number> {
  return new Promise((ok, fail) => {
    const s = createServer();
    s.on("error", fail);
    s.listen(0, "127.0.0.1", () => {
      const port = (s.address() as { port: number }).port;
      s.close(() => ok(port));
    });
  });
}

async function waitFor(url: string, server: ChildProcess) {
  const until = Date.now() + 60_000;
  while (Date.now() < until) {
    if (server.exitCode != null) throw new Error(`stl-server ended (${server.exitCode})`);
    try {
      await fetch(url);
      return;
    } catch {
      await new Promise((r) => setTimeout(r, 250));
    }
  }
  throw new Error(`stl-server did not answer at ${url}`);
}

export default async function globalSetup() {
  if (!existsSync(join(web, "dist", "index.html"))) throw new Error("web/dist not found: run npm run build first");
  const exe = serverProgram();
  // E2E_DATA_DIR: an existing data directory (tools/large_library.py make) for large.spec.ts,
  // kept afterwards; otherwise a new one with the fixtures, for smoke.spec.ts.
  const given = process.env.E2E_DATA_DIR;
  const root = given ?? mkdtempSync(join(tmpdir(), "stl-e2e-"));
  const data = given ?? join(root, "data");
  const archives = join(root, "archives");
  if (!given) {
    mkdirSync(data);
    for (const m of MODELS) {
      const path = join(archives, ...m.path.split("/"));
      mkdirSync(dirname(path), { recursive: true });
      writeFileSync(path, zip(m.members));
    }
    execFileSync(exe, ["create-admin", ADMIN, "--data-dir", data], { env: { ...process.env, STL_ADMIN_PASSWORD: PASSWORD }, stdio: "pipe" });
  }
  const port = await freePort();
  const server = spawn(exe, ["--data-dir", data, "--bind", `127.0.0.1:${port}`], {
    env: { ...process.env, STL_WEB_DIR: join(web, "dist"), STL_LOG: "warn" },
    stdio: ["ignore", "ignore", "inherit"],
  });
  const base = `http://127.0.0.1:${port}`;
  await waitFor(`${base}/api/auth/me`, server);
  process.env.E2E_BASE_URL = base;
  process.env.E2E_ARCHIVES = archives;
  return async () => {
    server.kill();
    await new Promise((r) => server.once("exit", r));
    if (!given) rmSync(root, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
  };
}
