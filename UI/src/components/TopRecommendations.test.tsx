import { render, screen, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import type { AssetMetrics } from "../lib/apiClient";
import { TopRecommendations } from "./TopRecommendations";

function metric(ticker: string, overrides: Partial<AssetMetrics> = {}): AssetMetrics {
  return {
    ticker,
    name: `Fund ${ticker}`,
    last_price_inr: 100,
    return_1y_pct: 10,
    volatility_pct: 12,
    sharpe_ratio: 1,
    trend: "Bullish",
    market_cap_cr: "N/A",
    pe_ratio: "N/A",
    pb_ratio: "N/A",
    debt_to_equity: "N/A",
    roe: "N/A",
    eps_ttm: "N/A",
    dividend_yield: "N/A",
    expense_ratio: "N/A",
    instrument_type: "Mutual Funds/ETFs",
    asset_class: "equity",
    ...overrides,
  };
}

describe("TopRecommendations", () => {
  it("renders nothing without metrics", () => {
    const { container } = render(<TopRecommendations metrics={[]} />);
    expect(container).toBeEmptyDOMElement();
  });

  it("ranks by goal score, not by Sharpe, when goal scores exist", () => {
    render(
      <TopRecommendations
        metrics={[
          metric("HI_SHARPE", { sharpe_ratio: 3, goal_score: 40 }),
          metric("BEST_FIT", { sharpe_ratio: 0.8, goal_score: 90 }),
        ]}
      />,
    );
    const group = screen.getByRole("heading", { name: /Top Mutual Funds\/ETFs · Equity/ }).parentElement as HTMLElement;
    const picks = within(group).getAllByRole("heading", { level: 5 });
    expect(picks.map((p) => p.textContent)).toEqual(["1.Fund BEST_FIT", "2.Fund HI_SHARPE"]);
    expect(screen.getByText(/Ranked by how well each fits your goal/)).toBeInTheDocument();
  });

  it("falls back to Sharpe for sessions without goal scores", () => {
    render(
      <TopRecommendations
        metrics={[
          metric("LOW", { sharpe_ratio: 0.5, asset_class: undefined }),
          metric("HIGH", { sharpe_ratio: 2, asset_class: undefined }),
        ]}
      />,
    );
    const picks = screen.getAllByRole("heading", { level: 5 });
    expect(picks[0]).toHaveTextContent("Fund HIGH");
    expect(screen.getByText(/Ranked by risk-adjusted return/)).toBeInTheDocument();
    expect(screen.getAllByText(/Sharpe .* Bullish trend/)).toHaveLength(2);
  });

  it("lists each asset class separately and shows the backtest numbers that earned the rank", () => {
    render(
      <TopRecommendations
        metrics={[
          metric("EQ", { goal_score: 70, cagr_pct: 14.2, max_drawdown_pct: -22.5, sharpe_hist: 0.9 }),
          metric("DB", { asset_class: "debt", goal_score: 80, cagr_pct: 6.8, max_drawdown_pct: -1.2, sharpe_hist: 1.4 }),
        ]}
      />,
    );
    expect(screen.getByRole("heading", { name: /Top Mutual Funds\/ETFs · Equity/ })).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: /Top Mutual Funds\/ETFs · Debt/ })).toBeInTheDocument();
    expect(screen.getByText("Goal fit 80/100 · 6.8% CAGR · -1.2% max drawdown · Sharpe 1.40")).toBeInTheDocument();
  });

  it("keeps only the top three per group", () => {
    const many = ["A", "B", "C", "D", "E"].map((t, i) => metric(t, { goal_score: 50 + i }));
    render(<TopRecommendations metrics={many} />);
    expect(screen.getAllByRole("heading", { level: 5 })).toHaveLength(3);
  });
});
