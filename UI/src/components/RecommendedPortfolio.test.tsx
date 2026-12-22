import { render, screen, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { PORTFOLIO } from "../testFixtures";
import { RecommendedPortfolio } from "./RecommendedPortfolio";

describe("RecommendedPortfolio", () => {
  it("renders nothing without positions", () => {
    const { container } = render(<RecommendedPortfolio positions={[]} />);
    expect(container).toBeEmptyDOMElement();
  });

  it("lists holdings largest first with weights and rupee amounts", () => {
    render(<RecommendedPortfolio positions={PORTFOLIO} />);
    const rows = within(screen.getByRole("table")).getAllByRole("row");
    // header, two holdings, total
    expect(rows).toHaveLength(4);
    expect(rows[1]).toHaveTextContent("Liquid Fund");
    expect(rows[1]).toHaveTextContent("90.0%");
    expect(rows[1]).toHaveTextContent("₹9,00,000");
    expect(rows[2]).toHaveTextContent("Nifty ETF");
    expect(rows[3]).toHaveTextContent("₹10,00,000");
  });

  it("summarises the allocation by asset class", () => {
    render(<RecommendedPortfolio positions={PORTFOLIO} />);
    expect(screen.getByRole("img", { name: "Allocation: Debt 90%, Equity 10%" })).toBeInTheDocument();
  });

  it("drops the amount column and total when no capital was given", () => {
    render(<RecommendedPortfolio positions={PORTFOLIO.map((p) => ({ ...p, amount_inr: null }))} />);
    expect(screen.queryByRole("columnheader", { name: "Amount" })).not.toBeInTheDocument();
    expect(within(screen.getByRole("table")).getAllByRole("row")).toHaveLength(3);
  });
});

describe("RecommendedPortfolio with partial data", () => {
  it("copes with a new asset class, a missing score and a missing amount", () => {
    render(
      <RecommendedPortfolio
        positions={[
          { ...PORTFOLIO[0], asset_class: "reit", goal_score: null, amount_inr: null },
          PORTFOLIO[1],
        ]}
      />,
    );
    const rows = within(screen.getByRole("table")).getAllByRole("row");
    const reit = rows.find((row) => row.textContent?.includes("NIFTYBEES.NS")) as HTMLElement;
    expect(reit).toHaveTextContent("—");
    expect(rows.at(-1)).toHaveTextContent("9,00,000");
  });
});
