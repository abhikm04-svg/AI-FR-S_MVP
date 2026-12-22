import { render, screen, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { GOAL_ASSESSMENT } from "../testFixtures";
import { GoalFit } from "./GoalFit";

describe("GoalFit", () => {
  it("names the goal and horizon", () => {
    render(<GoalFit assessment={GOAL_ASSESSMENT} />);
    expect(screen.getByRole("heading", { name: "Goal fit" })).toBeInTheDocument();
    expect(screen.getByText("Buying a home · 2 years horizon")).toBeInTheDocument();
  });

  it("shows the target mix, flagging a class whose target differs from the ideal", () => {
    render(<GoalFit assessment={GOAL_ASSESSMENT} />);
    expect(screen.getByText("(ideal 85%)")).toBeInTheDocument();
    // Gold had no eligible asset, so its ideal 5% was redistributed to 0%.
    const goldRow = screen.getByText("Gold").closest("li") as HTMLElement;
    expect(goldRow).toHaveTextContent("0% (ideal 5%)");
  });

  it("shows when the goal tightened the user's own risk band", () => {
    render(<GoalFit assessment={GOAL_ASSESSMENT} />);
    expect(screen.getByText("up to 20%")).toBeInTheDocument();
    expect(screen.getByText("(tightened)")).toBeInTheDocument();
  });

  it("does not claim tightening when the user's band was already the binding limit", () => {
    render(
      <GoalFit
        assessment={{
          ...GOAL_ASSESSMENT,
          effective_max_volatility_pct: 20,
          goal_volatility_cap_pct: 30,
          user_volatility_cap_pct: 20,
        }}
      />,
    );
    expect(screen.queryByText("(tightened)")).not.toBeInTheDocument();
  });

  it("lists what the ranking rewards, biggest weight first", () => {
    render(<GoalFit assessment={GOAL_ASSESSMENT} />);
    const section = screen.getByText("What the ranking rewards").parentElement as HTMLElement;
    const rows = within(section).getAllByRole("listitem").map((li) => li.textContent);
    expect(rows).toEqual(["Shallow drawdowns25%", "Sortino ratio20%", "Long-run return (CAGR)5%"]);
  });

  it("surfaces warnings and constraints", () => {
    render(<GoalFit assessment={GOAL_ASSESSMENT} />);
    expect(screen.getByText("Volatility limit 10% per holding")).toBeInTheDocument();
    const warnings = screen.getByRole("list", { name: "Warnings" });
    expect(warnings).toHaveTextContent("a 2-year goal tightens it to 10%");
  });

  it("omits the warnings box when there are none", () => {
    render(<GoalFit assessment={{ ...GOAL_ASSESSMENT, warnings: [] }} />);
    expect(screen.queryByRole("list", { name: "Warnings" })).not.toBeInTheDocument();
  });
});

describe("GoalFit with sparse data", () => {
  it("handles one year, a class the ideal mix lacks, unknown score names and nothing to warn about", () => {
    render(
      <GoalFit
        assessment={{
          ...GOAL_ASSESSMENT,
          horizon_years: 1,
          target_mix: { equity: 10, debt: 90, gold: 5 },
          ideal_mix: { equity: 10, debt: 90 },
          score_weights: { brand_new_metric: 1 },
          constraints: [],
          warnings: [],
        }}
      />,
    );
    expect(screen.getByText("Buying a home · 1 year horizon")).toBeInTheDocument();
    expect(screen.getByText("Gold").closest("li")).toHaveTextContent("5% (ideal 0%)");
    expect(screen.getByText("brand_new_metric")).toBeInTheDocument();
    expect(screen.queryByRole("list", { name: "Warnings" })).not.toBeInTheDocument();
    expect(screen.queryByText("Volatility limit 10% per holding")).not.toBeInTheDocument();
  });
});
