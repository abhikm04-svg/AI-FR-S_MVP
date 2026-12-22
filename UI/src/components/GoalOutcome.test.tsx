import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { BACKTEST } from "../testFixtures";
import { GoalOutcome } from "./GoalOutcome";

const OUTCOME = BACKTEST.goal_outcome!;

describe("GoalOutcome", () => {
  it("leads with the chance of reaching the target and the chance of a loss", () => {
    render(<GoalOutcome outcome={OUTCOME} />);
    expect(screen.getByText("62%")).toBeInTheDocument();
    expect(screen.getByText("chance of reaching ₹10,00,000 grown to ₹12,00,000")).toBeInTheDocument();
    expect(screen.getByText("4%")).toBeInTheDocument();
  });

  it("shows poor, typical and good cases as multiples and rupees", () => {
    render(<GoalOutcome outcome={OUTCOME} />);
    expect(screen.getByText("1.02×")).toBeInTheDocument();
    expect(screen.getByText("1.14×")).toBeInTheDocument();
    expect(screen.getByText("1.27×")).toBeInTheDocument();
    expect(screen.getByText("₹11,40,000")).toBeInTheDocument();
    expect(screen.getByText(/5,000 simulated paths over 2 years/)).toBeInTheDocument();
  });

  it("shows only multiples, with no target probability, when no capital or target was given", () => {
    render(
      <GoalOutcome
        outcome={{
          ...OUTCOME,
          probability_of_target: null,
          start_value_inr: null,
          p10_inr: null,
          p50_inr: null,
          p90_inr: null,
          target_inr: null,
        }}
      />,
    );
    expect(screen.queryByText(/chance of reaching/)).not.toBeInTheDocument();
    expect(screen.getByText("1.14×")).toBeInTheDocument();
    expect(screen.queryByText(/₹/)).not.toBeInTheDocument();
  });

  it("says when the simulation assumes less than the tested years returned", () => {
    render(<GoalOutcome outcome={{ ...OUTCOME, history_return_pct: 20.75, assumed_return_pct: 10.2 }} />);
    expect(screen.getByText(/The tested years returned 20\.8% a year/)).toHaveTextContent(
      "the simulation uses 10.2%",
    );
  });

  it("says nothing about assumptions when the tested return was used as it was", () => {
    render(<GoalOutcome outcome={{ ...OUTCOME, history_return_pct: 6.9, assumed_return_pct: 6.9 }} />);
    expect(screen.queryByText(/The tested years returned/)).not.toBeInTheDocument();
  });

  it("does not present a target probability of zero as missing", () => {
    render(<GoalOutcome outcome={{ ...OUTCOME, probability_of_target: 0 }} />);
    expect(screen.getByText("0%")).toBeInTheDocument();
  });
});

describe("GoalOutcome without a target or an amount", () => {
  it("shows only what is known", () => {
    render(
      <GoalOutcome
        outcome={{
          ...OUTCOME,
          horizon_years: 1,
          probability_of_target: null,
          p10_inr: null,
          p50_inr: null,
          p90_inr: null,
          start_value_inr: null,
          target_inr: null,
        }}
      />,
    );
    expect(screen.getByText(/over 1 year,/)).toBeInTheDocument();
    expect(screen.queryByText(/chance of reaching/)).not.toBeInTheDocument();
    expect(screen.queryByText(/₹/)).not.toBeInTheDocument();
    expect(screen.getByText("1.14×")).toBeInTheDocument();
  });
});
