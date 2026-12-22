import { describe, expect, it } from "vitest";
import type { AssetMetrics } from "./apiClient";
import { groupByTypeAndClass } from "./groupByCategory";

function metric(ticker: string, instrument_type?: string, asset_class?: string): AssetMetrics {
  return {
    ticker,
    name: ticker,
    last_price_inr: 100,
    return_1y_pct: 10,
    volatility_pct: 15,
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
    instrument_type,
    asset_class,
  };
}

describe("groupByTypeAndClass", () => {
  it("keeps debt and equity funds in separate groups so they are never ranked together", () => {
    const groups = groupByTypeAndClass([
      metric("EQ1", "Mutual Funds/ETFs", "equity"),
      metric("DT1", "Mutual Funds/ETFs", "debt"),
      metric("EQ2", "Mutual Funds/ETFs", "equity"),
      metric("S1", "Stocks", "equity"),
    ]);
    expect(groups.map((g) => g.label)).toEqual([
      "Mutual Funds/ETFs · Equity",
      "Mutual Funds/ETFs · Debt",
      "Stocks · Equity",
    ]);
    expect(groups[0].items.map((m) => m.ticker)).toEqual(["EQ1", "EQ2"]);
  });

  it("falls back to Other / no class for sessions checkpointed before those fields existed", () => {
    const groups = groupByTypeAndClass([metric("A", "Stocks"), metric("B", undefined)]);
    expect(groups.map((g) => g.label)).toEqual(["Stocks", "Other"]);
  });

  it("returns nothing for no metrics", () => {
    expect(groupByTypeAndClass([])).toEqual([]);
  });
});
