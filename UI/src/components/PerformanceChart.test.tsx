import { render, screen } from "@testing-library/react";
import { cloneElement, type ReactElement } from "react";
import { describe, expect, it, vi } from "vitest";
import { PerformanceChart, buildChartRows } from "./PerformanceChart";

// jsdom has no layout, so give the chart a size and it draws.
vi.mock("recharts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("recharts")>()),
  ResponsiveContainer: ({ children }: { children: ReactElement<{ width: number; height: number }> }) =>
    cloneElement(children, { width: 600, height: 360 }),
}));

describe("buildChartRows", () => {
  it("merges multiple tickers onto rows keyed by date", () => {
    const rows = buildChartRows({
      A: [
        { date: "2024-01-01", value: 100 },
        { date: "2024-01-02", value: 101 },
      ],
      B: [{ date: "2024-01-01", value: 100 }],
    });
    expect(rows).toEqual([
      { date: "2024-01-01", A: 100, B: 100 },
      { date: "2024-01-02", A: 101 },
    ]);
  });

  it("returns an empty array for no series", () => {
    expect(buildChartRows({})).toEqual([]);
  });
});

describe("PerformanceChart", () => {
  it("shows a fallback message when there is no data", () => {
    render(<PerformanceChart series={{}} />);
    expect(screen.getByText(/No price history available/)).toBeInTheDocument();
  });

  it("renders a chart heading when data is present", () => {
    render(
      <PerformanceChart
        series={{ AAA: [{ date: "2024-01-01", value: 100 }] }}
        names={{ AAA: "Alpha Fund" }}
      />,
    );
    expect(screen.getByText("Comparative Performance (Normalized)")).toBeInTheDocument();
  });

  it("takes a custom title and description", () => {
    render(
      <PerformanceChart
        series={{ AAA: [{ date: "2024-01-01", value: 100 }] }}
        title="Recommended portfolio vs benchmark"
        description="Rebalanced yearly."
      />,
    );
    expect(screen.getByText("Recommended portfolio vs benchmark")).toBeInTheDocument();
    expect(screen.getByText("Rebalanced yearly.")).toBeInTheDocument();
  });
});

describe("PerformanceChart legend", () => {
  it("labels each line with the asset's name, or its ticker when unknown", () => {
    const point = [{ date: "2024-01-01", value: 100 }];
    render(<PerformanceChart series={{ AAA: point, BBB: point }} names={{ AAA: "Alpha Fund" }} />);
    expect(screen.getByText("Alpha Fund")).toBeInTheDocument();
    expect(screen.getByText("BBB")).toBeInTheDocument();
  });
});
