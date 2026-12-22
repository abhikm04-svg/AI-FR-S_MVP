// @vitest-environment node
/// <reference types="node" />
import { spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { afterAll, describe, expect, it, vi } from "vitest";
import NoSkipReporter, { unrunTests } from "./noSkipReporter";

// Runs a real vitest over a throwaway project: the only honest proof that the
// gate turns red is its exit code.
const ui = process.cwd();
const scratch = join(ui, "node_modules", ".gate-probe");
mkdirSync(scratch, { recursive: true });
afterAll(() => rmSync(scratch, { recursive: true, force: true }));

function run(body: string) {
  const project = mkdtempSync(join(scratch, "p-"));
  // Its own empty config, so the app's (and its setup files) aren't picked up.
  writeFileSync(join(project, "vitest.config.mjs"), "export default {};\n");
  writeFileSync(
    join(project, "probe.test.mjs"),
    `import { describe, expect, it } from "vitest";\n${body}`,
  );
  const result = spawnSync(
    process.execPath,
    [
      join(ui, "node_modules", "vitest", "vitest.mjs"),
      "run",
      "--root",
      project,
      "--allowOnly=false",
      "--reporter=default",
      `--reporter=${resolve(ui, "src/test/noSkipReporter.ts")}`,
    ],
    { cwd: project, encoding: "utf-8", env: { ...process.env, CI: "" } },
  );
  return { code: result.status, output: result.stdout + result.stderr };
}

const PASSING = 'it("ok", () => expect(1).toBe(1));';

describe("the no-skip gate", () => {
  it("passes a run where everything ran", () => {
    const { code, output } = run(PASSING);
    expect(output).not.toContain("GATE:");
    expect(code).toBe(0);
  });

  it.each([
    ["it.skip", 'it.skip("later", () => {});'],
    ["it.todo", 'it.todo("write me");'],
    ["describe.skip", 'describe.skip("group", () => { it("inner", () => {}); });'],
    ["a skip decided while running", 'it("maybe", (ctx) => ctx.skip());'],
    ["it.skipIf", 'it.skipIf(true)("conditional", () => {});'],
  ])("fails a run containing %s", (_, body) => {
    const { code, output } = run(`${PASSING}\n${body}`);
    expect(output).toContain("GATE: these tests did not run");
    expect(code).not.toBe(0);
  });

  it("fails a run narrowed with .only", () => {
    expect(run(`${PASSING}\nit.only("just me", () => {});`).code).not.toBe(0);
  });
}, 60_000);

describe("unrunTests", () => {
  const test = (fullName: string, state: string) => ({ fullName, result: () => ({ state }) });
  const module = (moduleId: string, ...tests: ReturnType<typeof test>[]) => ({
    moduleId,
    children: { allTests: () => tests },
  });

  it("names every test that was skipped, left as a todo or never started, in any module", () => {
    const modules = [
      module("C:/app/a.test.ts", test("ran", "passed"), test("broke", "failed"), test("group > skipped", "skipped")),
      module("C:/app/b.test.ts", test("never started", "pending")),
    ];
    expect(unrunTests(modules)).toEqual(["a.test.ts > group > skipped", "b.test.ts > never started"]);
  });

  it("turns the run red only when something did not run", () => {
    const log = vi.spyOn(console, "error").mockImplementation(() => {});
    const before = process.exitCode;

    new NoSkipReporter().onTestRunEnd();
    new NoSkipReporter().onTestRunEnd([module("a.test.ts", test("ran", "passed"))]);
    expect(process.exitCode).toBe(before);
    expect(log).not.toHaveBeenCalled();

    new NoSkipReporter().onTestRunEnd([module("a.test.ts", test("skipped", "skipped"))]);
    expect(process.exitCode).toBe(1);
    expect(log).toHaveBeenCalledWith(expect.stringContaining("skipped"));

    process.exitCode = before;
    log.mockRestore();
  });
});
