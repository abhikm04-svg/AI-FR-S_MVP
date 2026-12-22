import { describe, expect, it } from "vitest";
import { deriveCardStates } from "./agentStates";

describe("deriveCardStates", () => {
  it("all pending while the session hasn't started", () => {
    expect(deriveCardStates(null, "pending")).toEqual({
      researcher: "pending",
      analyst: "pending",
      backtester: "pending",
      reporter: "pending",
    });
  });

  it("researcher active once running with no node status yet", () => {
    expect(deriveCardStates(null, "running")).toEqual({
      researcher: "active",
      analyst: "pending",
      backtester: "pending",
      reporter: "pending",
    });
  });

  it("analyst active once researcher completes", () => {
    expect(deriveCardStates("analyzing", "running")).toEqual({
      researcher: "done",
      analyst: "active",
      backtester: "pending",
      reporter: "pending",
    });
  });

  it("backtester active once the analyst has picked its shortlist", () => {
    expect(deriveCardStates("backtesting", "running")).toEqual({
      researcher: "done",
      analyst: "done",
      backtester: "active",
      reporter: "pending",
    });
  });

  it("reporter active once the backtest completes", () => {
    expect(deriveCardStates("reporting", "running")).toEqual({
      researcher: "done",
      analyst: "done",
      backtester: "done",
      reporter: "active",
    });
  });

  it("all done when the run finishes successfully", () => {
    const done = { researcher: "done", analyst: "done", backtester: "done", reporter: "done" };
    expect(deriveCardStates("done", "completed")).toEqual(done);
    expect(deriveCardStates(null, "completed")).toEqual(done);
  });

  it.each([
    ["researcher", { researcher: "error", analyst: "pending", backtester: "pending", reporter: "pending" }],
    ["analyst", { researcher: "done", analyst: "error", backtester: "pending", reporter: "pending" }],
    ["backtester", { researcher: "done", analyst: "done", backtester: "error", reporter: "pending" }],
    ["reporter", { researcher: "done", analyst: "done", backtester: "done", reporter: "error" }],
  ])("flags the %s card when that is where the run failed", (failedStep, expected) => {
    expect(deriveCardStates(null, "failed", failedStep)).toEqual(expected);
  });

  it("flags nothing when a failed run's step is unknown", () => {
    expect(deriveCardStates(null, "failed", null)).toEqual({
      researcher: "pending",
      analyst: "pending",
      backtester: "pending",
      reporter: "pending",
    });
  });
});
