/// <reference types="node" />
/**
 * Starts what the browser tests talk to: a production build of this UI and the
 * real API -- over fake market data (python -m backend.testing.e2e_server), or,
 * for the live test, over the real services (python -m backend.testing.live_server).
 * Everything started here is stopped here.
 */
import { execFileSync, spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { existsSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { preview } from "vite";

const ui = resolve(__dirname, "..");
const backend = resolve(ui, "..", "backend");

function python(): string {
  const venv = [".venv/Scripts/python.exe", ".venv/bin/python"].map((p) => resolve(ui, "..", p));
  return process.env.PYTHON ?? venv.find((p) => existsSync(p)) ?? "python";
}

function freePort(): Promise<number> {
  return new Promise((done) => {
    const server = createServer().listen(0, "127.0.0.1", () => {
      const { port } = server.address() as { port: number };
      server.close(() => done(port));
    });
  });
}

export default () => start(false);

export async function start(live: boolean) {
  const apiPort = await freePort();
  const uiPort = await freePort();
  const api = `http://127.0.0.1:${apiPort}`;
  const origin = `http://127.0.0.1:${uiPort}`;
  const outDir = mkdtempSync(join(tmpdir(), "finagents-e2e-"));

  execFileSync(
    process.execPath,
    [join(ui, "node_modules", "vite", "bin", "vite.js"), "build", "--outDir", outDir, "--emptyOutDir"],
    { cwd: ui, stdio: "pipe", env: { ...process.env, NODE_ENV: "production", VITE_API_BASE_URL: api } },
  );

  let log = "";
  const stopFile = join(outDir, "stop-api");
  const investor = randomUUID(); // the live server removes what this investor created once it stops
  const options = ["--port", `${apiPort}`, "--origin", origin, "--stop-file", stopFile];
  const args = live
    ? ["-m", "backend.testing.live_server", ...options, "--user-id", investor]
    : ["-m", "backend.testing.e2e_server", ...options];
  const server = spawn(python(), args, { cwd: backend, stdio: ["ignore", "pipe", "pipe"] });
  for (const stream of [server.stdout, server.stderr]) stream.on("data", (chunk) => (log += chunk));
  const exited = new Promise<number | null>((done) => server.on("exit", done));

  const stopApi = async () => {
    writeFileSync(stopFile, ""); // the server drops its database and exits
    const timer = setTimeout(() => server.kill(), 30_000);
    const code = await exited;
    clearTimeout(timer);
    if (code !== 0) throw new Error(`The test API exited with ${code}:\n${log}`);
  };

  const deadline = Date.now() + 120_000;
  while (!(await fetch(`${api}/health`).then((r) => r.ok, () => false))) {
    if (server.exitCode !== null || Date.now() > deadline) {
      server.kill();
      throw new Error(`The test API did not start:\n${log}`);
    }
    await new Promise((done) => setTimeout(done, 300));
  }

  const site = await preview({ root: ui, build: { outDir }, preview: { host: "127.0.0.1", port: uiPort, strictPort: true } });
  process.env.E2E_BASE_URL = origin;
  process.env.E2E_API_URL = api;
  process.env.E2E_USER_ID = investor;

  return async () => {
    await new Promise((done) => site.httpServer.close(done));
    await stopApi();
    rmSync(outDir, { recursive: true, force: true });
  };
}
