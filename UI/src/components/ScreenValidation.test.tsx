import { render, screen, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { BACKTEST } from "../testFixtures";
import { ScreenValidation } from "./ScreenValidation";

const VALIDATION = BACKTEST.screen_validation!;

describe("ScreenValidation", () => {
  it("compares the goal-aware rule with the plain Sharpe rule", () => {
    render(<ScreenValidation validation={VALIDATION} />);
    const goal = screen.getByRole("rowheader", { name: "Goal-weighted score" }).closest("tr") as HTMLElement;
    expect(within(goal).getAllByRole("cell").map((c) => c.textContent)).toEqual(["+1.80%", "60%", "0.12", "+2.4%"]);
    const sharpe = screen.getByRole("rowheader", { name: "Highest 1Y Sharpe" }).closest("tr") as HTMLElement;
    expect(within(sharpe).getAllByRole("cell").map((c) => c.textContent)).toEqual(["-0.40%", "45%", "-0.03", "-0.6%"]);
  });

  it("explains how the test was run", () => {
    render(<ScreenValidation validation={VALIDATION} />);
    expect(
      screen.getByText(/ranked 120 assets using only the year before, then the top 10 per asset class/),
    ).toBeInTheDocument();
  });

  it("states whether the goal rule beat Sharpe, and hedges on the small sample", () => {
    render(<ScreenValidation validation={{ ...VALIDATION, periods: 4 }} />);
    expect(screen.getByText(/beat the plain Sharpe ranking by 2\.2 points.*suggestive at best/)).toBeInTheDocument();
  });

  it("says when the goal rule trailed", () => {
    render(
      <ScreenValidation
        validation={{
          ...VALIDATION,
          goal_rule: { ...VALIDATION.goal_rule, mean_excess_return_pct: -1 },
        }}
      />,
    );
    expect(screen.getByText(/trailed the plain Sharpe ranking by 0\.6 points/)).toBeInTheDocument();
  });

  it("refuses to draw a conclusion from fewer than three steps", () => {
    render(<ScreenValidation validation={{ ...VALIDATION, periods: 2 }} />);
    expect(screen.getByText("Only 2 yearly steps could be tested, so treat this as anecdotal.")).toBeInTheDocument();
    expect(screen.queryByText(/plain Sharpe ranking by/)).not.toBeInTheDocument();
  });
});

describe("ScreenValidation verdicts", () => {
  it("says a single step is anecdotal", () => {
    render(<ScreenValidation validation={{ ...VALIDATION, periods: 1 }} />);
    expect(screen.getByText(/Only 1 yearly step could be tested/)).toBeInTheDocument();
  });

  it("uses the plural for two steps", () => {
    render(<ScreenValidation validation={{ ...VALIDATION, periods: 2 }} />);
    expect(screen.getByText(/Only 2 yearly steps could be tested/)).toBeInTheDocument();
  });

  it("admits when the goal-aware ranking did worse", () => {
    render(
      <ScreenValidation
        validation={{ ...VALIDATION, goal_rule: { ...VALIDATION.goal_rule, mean_excess_return_pct: -2 } }}
      />,
    );
    expect(screen.getByText(/trailed the plain Sharpe ranking by 1.6 points/)).toBeInTheDocument();
  });
});

describe("ScreenValidation drawdown edge", () => {
  it("says how much shallower the top group's worst fall was", () => {
    render(<ScreenValidation validation={VALIDATION} />);
    expect(screen.getByText(/worst fall in the following year was 2\.4 points shallower/)).toBeInTheDocument();
  });

  it("says when the top group fell further than average", () => {
    render(
      <ScreenValidation
        validation={{ ...VALIDATION, goal_rule: { ...VALIDATION.goal_rule, drawdown_edge_pct: -1.5 } }}
      />,
    );
    expect(screen.getByText(/worst fall in the following year was 1\.5 points deeper/)).toBeInTheDocument();
  });

  it("leaves the fall out for results saved before it was measured", () => {
    const { drawdown_edge_pct: _goal, ...goal } = VALIDATION.goal_rule;
    const { drawdown_edge_pct: _sharpe, ...sharpe } = VALIDATION.sharpe_rule;
    render(<ScreenValidation validation={{ ...VALIDATION, goal_rule: goal, sharpe_rule: sharpe }} />);
    expect(screen.queryByText(/worst fall in the following year/)).not.toBeInTheDocument();
    const row = screen.getByRole("rowheader", { name: "Goal-weighted score" }).closest("tr") as HTMLElement;
    expect(within(row).getAllByRole("cell").map((c) => c.textContent)).toEqual(["+1.80%", "60%", "0.12", "—"]);
  });
});
