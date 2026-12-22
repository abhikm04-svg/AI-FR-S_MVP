/// <reference types="node" />
/**
 * Gate reporter: a test that did not run proves nothing, so a run with any
 * skipped or todo test exits non-zero. (`.only` is rejected by `allowOnly: false`.)
 */

export interface TestCaseLike {
  fullName: string;
  result(): { state: string };
}

export interface TestModuleLike {
  moduleId: string;
  children: { allTests(): Iterable<TestCaseLike> };
}

export function unrunTests(modules: readonly TestModuleLike[]): string[] {
  return modules.flatMap((module) =>
    [...module.children.allTests()]
      // Only a pass or a fail proves it ran; skipped, todo and "never started" don't.
      .filter((test) => !["passed", "failed"].includes(test.result().state))
      .map((test) => `${module.moduleId.split("/").pop()} > ${test.fullName}`),
  );
}

export default class NoSkipReporter {
  onTestRunEnd(modules: readonly TestModuleLike[] = []): void {
    const unrun = unrunTests(modules);
    if (unrun.length === 0) return;
    console.error(`GATE: these tests did not run:\n${unrun.map((name) => `  ${name}`).join("\n")}`);
    process.exitCode = 1;
  }
}
