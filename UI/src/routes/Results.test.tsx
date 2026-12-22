import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { usePriceHistory, useSessionDetail } from "../hooks/useSessions";
import type { AssetMetrics, SessionDetail } from "../lib/apiClient";
import { BACKTEST, GOAL_ASSESSMENT, PORTFOLIO } from "../testFixtures";
import { Results } from "./Results";

vi.mock("react-router-dom", () => ({
  useParams: () => ({ sessionId: "session-1" }),
  Link: ({ to, children }: { to: string; children: React.ReactNode }) => <a href={to}>{children}</a>,
}));

vi.mock("../hooks/useSessions", () => ({
  useSessionDetail: vi.fn(),
  usePriceHistory: vi.fn(),
}));

const METRIC: AssetMetrics = {
  ticker: "AAA.NS",
  name: "Alpha Fund",
  last_price_inr: 100,
  return_1y_pct: 10,
  volatility_pct: 12,
  sharpe_ratio: 1.1,
  trend: "Bullish",
  market_cap_cr: "N/A",
  pe_ratio: "N/A",
  pb_ratio: "N/A",
  debt_to_equity: "N/A",
  roe: "N/A",
  eps_ttm: "N/A",
  dividend_yield: "N/A",
  expense_ratio: "N/A",
};

function session(overrides: Partial<SessionDetail> = {}): SessionDetail {
  return {
    id: "session-1",
    thread_id: "t1",
    goal: "Wealth Creation",
    status: "completed",
    error_message: null,
    created_at: "2026-01-01T00:00:00Z",
    final_thesis: "# Executive Summary\n\nGood picks ahead.",
    analyzed_metrics: [METRIC],
    ...overrides,
  };
}

function showSession(data: SessionDetail | undefined, extra: Record<string, unknown> = {}) {
  vi.mocked(useSessionDetail).mockReturnValue({ data, isLoading: false, ...extra } as never);
}

describe("Results", () => {
  beforeEach(() => {
    vi.mocked(usePriceHistory).mockReturnValue({ data: {} } as never);
  });

  it("shows a loading state before data arrives", () => {
    vi.mocked(useSessionDetail).mockReturnValue({ data: undefined, isLoading: true } as never);
    render(<Results />);
    expect(screen.getByText("Loading results…")).toBeInTheDocument();
  });

  it("explains a load failure and lets the user retry", async () => {
    const refetch = vi.fn();
    showSession(undefined, { isError: true, error: new Error("Session not found"), refetch });
    render(<Results />);
    expect(screen.getByRole("alert")).toHaveTextContent("Couldn't load this report");
    expect(screen.getByRole("alert")).toHaveTextContent("Session not found");
    await userEvent.click(screen.getByRole("button", { name: "Try again" }));
    expect(refetch).toHaveBeenCalledTimes(1);
  });

  it("shows why a failed run produced no report instead of an empty one", () => {
    showSession(session({ status: "failed", error_message: "No fund passed the goal screen.", final_thesis: undefined }));
    render(<Results />);
    expect(screen.getByRole("alert")).toHaveTextContent("No fund passed the goal screen.");
    expect(screen.getByRole("link", { name: /try again/i })).toHaveAttribute("href", "/");
    expect(screen.queryByText("Final Investment Report")).not.toBeInTheDocument();
  });

  it("points a still-running analysis back to its progress page", () => {
    showSession(session({ status: "running" }));
    render(<Results />);
    expect(screen.getByRole("link", { name: "Watch its progress" })).toHaveAttribute("href", "/analysis/session-1");
    expect(screen.queryByText("Final Investment Report")).not.toBeInTheDocument();
  });

  it("renders the thesis and metrics for a session from before goal-aware backtesting", () => {
    showSession(session());
    render(<Results />);
    expect(screen.getByRole("heading", { name: "Executive Summary" })).toBeInTheDocument();
    // Appears twice: once in the Top Recommendations grid, once in the per-category metrics table.
    expect(screen.getAllByText("Alpha Fund").length).toBeGreaterThan(0);
    expect(screen.queryByRole("heading", { name: "Goal fit" })).not.toBeInTheDocument();
    expect(screen.queryByRole("heading", { name: "Backtest results" })).not.toBeInTheDocument();
  });

  it("shows every analysis section once the goal assessment, portfolio and backtest exist", () => {
    showSession(session({ goal_assessment: GOAL_ASSESSMENT, portfolio: PORTFOLIO, backtest: BACKTEST }));
    render(<Results />);
    for (const heading of [
      "Goal fit",
      "Recommended portfolio",
      "Backtest results",
      "Will it reach your goal?",
      "Would this rule have worked? (out of sample)",
      "Does the screen pick winners?",
    ]) {
      expect(screen.getByRole("heading", { name: heading })).toBeInTheDocument();
    }
  });

  it("omits the goal-outcome, out-of-sample and screen-validation sections when the backtest has none", () => {
    showSession(
      session({
        goal_assessment: GOAL_ASSESSMENT,
        portfolio: PORTFOLIO,
        backtest: { ...BACKTEST, goal_outcome: null, screen_validation: null, out_of_sample: null },
      }),
    );
    render(<Results />);
    expect(screen.getByRole("heading", { name: "Backtest results" })).toBeInTheDocument();
    expect(screen.queryByRole("heading", { name: "Will it reach your goal?" })).not.toBeInTheDocument();
    expect(screen.queryByRole("heading", { name: "Does the screen pick winners?" })).not.toBeInTheDocument();
    expect(screen.queryByRole("heading", { name: "Would this rule have worked? (out of sample)" })).not.toBeInTheDocument();
  });

  it("credits all four agents", () => {
    showSession(session());
    render(<Results />);
    for (const name of ["Chanakya", "Aryabhata", "Ramanujan", "Tagore"]) {
      expect(screen.getByText(name)).toBeInTheDocument();
    }
  });

  it("only requests price history for a completed session", () => {
    showSession(session({ status: "running" }));
    render(<Results />);
    expect(usePriceHistory).toHaveBeenLastCalledWith(undefined);
  });
});

describe("Results with sparse sessions", () => {
  beforeEach(() => vi.mocked(usePriceHistory).mockReturnValue({ data: undefined } as never));

  it.each([
    [30_000, "just now"],
    [5 * 60_000, "5m ago"],
    [3 * 3_600_000, "3h ago"],
    [2 * 86_400_000, "2d ago"],
  ])("says how long ago a report from %i ms back was made", (age, label) => {
    showSession(session({ created_at: new Date(Date.now() - age).toISOString() }));
    render(<Results />);
    expect(screen.getByText(`Generated ${label}`)).toBeInTheDocument();
  });

  it("explains a failure that recorded no reason", () => {
    showSession(session({ status: "failed", error_message: null }));
    render(<Results />);
    expect(screen.getByRole("alert")).toHaveTextContent("The analysis could not be completed.");
  });

  it("renders a report that has no thesis, metrics or price history", () => {
    showSession(session({ final_thesis: undefined, analyzed_metrics: undefined }));
    render(<Results />);
    expect(screen.getByText("Final Investment Report")).toBeInTheDocument();
    expect(screen.getByText("No assets to plot.")).toBeInTheDocument();
  });
});
