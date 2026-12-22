import { render, screen, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { BACKTEST } from "../testFixtures";
import { OutOfSample } from "./OutOfSample";

const RESULT = BACKTEST.out_of_sample!;
const LABEL = "Policy mix: 10% Nifty 50 / 90% Median debt fund";

describe("OutOfSample", () => {
  it("compares the chained rule with its benchmark", () => {
    render(<OutOfSample result={RESULT} benchmarkLabel={LABEL} />);
    const cagr = screen.getByRole("rowheader", { name: "CAGR" }).closest("tr") as HTMLElement;
    expect(within(cagr).getAllByRole("cell").map((c) => c.textContent)).toEqual(["5.6%", "6.2%"]);
    const drawdown = screen.getByRole("rowheader", { name: "Max drawdown" }).closest("tr") as HTMLElement;
    expect(within(drawdown).getAllByRole("cell").map((c) => c.textContent)).toEqual(["-5.1%", "-3.9%"]);
  });

  it("explains that only past information was used and names the benchmark", () => {
    render(<OutOfSample result={RESULT} benchmarkLabel={LABEL} />);
    expect(screen.getByText(/from 2022-01-03 to 2026-01-01.*only the history known that day/)).toBeInTheDocument();
    expect(screen.getByText(new RegExp(`Benchmark: ${LABEL}`))).toBeInTheDocument();
  });

  it("counts the years the rule beat its benchmark and hedges on the small sample", () => {
    render(<OutOfSample result={RESULT} benchmarkLabel={LABEL} />);
    expect(screen.getByText(/beat its benchmark in 1 of 4 years.*suggestive at best.*still flattered/)).toBeInTheDocument();
  });

  it("refuses to draw a conclusion from fewer than three years", () => {
    render(<OutOfSample result={{ ...RESULT, periods: 2, periods_beating_benchmark: 2 }} benchmarkLabel={LABEL} />);
    expect(
      screen.getByText("Only 2 yearly steps could be tested (it beat its benchmark in 2 of 2 years), so treat this as anecdotal."),
    ).toBeInTheDocument();
  });

  it("still shows the rule's own figures when there is no benchmark", () => {
    render(<OutOfSample result={{ ...RESULT, benchmark: null }} benchmarkLabel={LABEL} />);
    expect(screen.queryByRole("columnheader", { name: "Benchmark" })).not.toBeInTheDocument();
    expect(screen.getByText("4 yearly steps were tested; there was no benchmark to compare them with.")).toBeInTheDocument();
  });
});
