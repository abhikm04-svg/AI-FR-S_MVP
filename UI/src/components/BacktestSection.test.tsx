import { render, screen, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { BACKTEST } from "../testFixtures";
import { BacktestSection } from "./BacktestSection";

describe("BacktestSection", () => {
  it("states the period it covers and charts the portfolio against its benchmark", () => {
    render(<BacktestSection backtest={BACKTEST} />);
    expect(screen.getByText("Backtest: portfolio vs benchmark")).toBeInTheDocument();
    expect(screen.getByText(/2021-01-01 to 2026-01-01, rebalanced annual, against 10% Nifty 50/)).toBeInTheDocument();
    expect(screen.getByText("5.0 years of history, 2021-01-01 to 2026-01-01")).toBeInTheDocument();
  });

  it("compares portfolio and benchmark risk and return measure by measure", () => {
    render(<BacktestSection backtest={BACKTEST} />);
    const row = screen.getByRole("rowheader", { name: "Max drawdown" }).closest("tr") as HTMLElement;
    const cells = within(row).getAllByRole("cell").map((c) => c.textContent);
    expect(cells).toEqual(["-3.1%", "-4.0%"]);

    const tail = screen.getByRole("rowheader", { name: "Daily VaR (95%)" }).closest("tr") as HTMLElement;
    expect(within(tail).getAllByRole("cell").map((c) => c.textContent)).toEqual(["0.20%", "0.30%"]);

    const underwater = screen.getByRole("rowheader", { name: "Longest time under water" }).closest("tr") as HTMLElement;
    expect(within(underwater).getAllByRole("cell")[0]).toHaveTextContent("95 days");
  });

  it("reports benchmark-relative statistics", () => {
    render(<BacktestSection backtest={BACKTEST} />);
    expect(screen.getByText("+0.8%")).toBeInTheDocument();
    expect(screen.getByText("101%")).toBeInTheDocument();
    expect(screen.getByText("88%")).toBeInTheDocument();
    expect(screen.getByText("0.92")).toBeInTheDocument();
  });

  it("shows calendar-year returns, with a dash where the benchmark has no value", () => {
    render(<BacktestSection backtest={BACKTEST} />);
    const last = screen.getByRole("rowheader", { name: /2025/ }).closest("tr") as HTMLElement;
    expect(within(last).getAllByRole("cell").map((c) => c.textContent)).toEqual(["-0.5%", "—"]);
    expect(screen.getByText(/first and last years may cover only part of the year/)).toBeInTheDocument();
  });

  it("is honest about what a backtest cannot show", () => {
    render(<BacktestSection backtest={BACKTEST} />);
    expect(screen.getByText("What this backtest cannot tell you")).toBeInTheDocument();
    expect(screen.getByText(/survivorship bias/)).toBeInTheDocument();
    expect(screen.getByText("Weights capped at 40% per holding.")).toBeInTheDocument();
  });

  it("drops the benchmark columns and the relative block when there is no benchmark", () => {
    render(
      <BacktestSection
        backtest={{
          ...BACKTEST,
          benchmark: null,
          relative: null,
          curve: BACKTEST.curve.map((p) => ({ ...p, benchmark: null })),
        }}
      />,
    );
    expect(screen.queryByRole("columnheader", { name: "Benchmark" })).not.toBeInTheDocument();
    expect(screen.queryByText("Against the benchmark")).not.toBeInTheDocument();
    const row = screen.getByRole("rowheader", { name: "Max drawdown" }).closest("tr") as HTMLElement;
    expect(within(row).getAllByRole("cell")).toHaveLength(1);
  });
});
