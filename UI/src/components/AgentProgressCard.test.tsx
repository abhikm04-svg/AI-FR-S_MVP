import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { AgentProgressCard } from "./AgentProgressCard";

describe("AgentProgressCard", () => {
  it("renders the agent name, role, and pending label", () => {
    render(
      <AgentProgressCard
        icon="🕵️"
        name="Chanakya"
        role="Market Researcher"
        description="Scans NSE/BSE for stocks, ETFs, and Gold."
        variant="researcher"
        state="pending"
      />,
    );
    expect(screen.getByText(/Chanakya/)).toBeInTheDocument();
    expect(screen.getByText(/Market Researcher/)).toBeInTheDocument();
    expect(screen.getByText("Waiting…")).toBeInTheDocument();
  });

  it("shows a live progress indicator only while active", () => {
    const { rerender } = render(
      <AgentProgressCard
        icon="🕵️"
        name="Chanakya"
        role="Market Researcher"
        description="Scans NSE/BSE for stocks, ETFs, and Gold."
        variant="researcher"
        state="pending"
      />,
    );
    expect(screen.queryByRole("progressbar")).not.toBeInTheDocument();

    rerender(
      <AgentProgressCard
        icon="🕵️"
        name="Chanakya"
        role="Market Researcher"
        description="Scans NSE/BSE for stocks, ETFs, and Gold."
        variant="researcher"
        state="active"
      />,
    );
    expect(screen.getByRole("progressbar")).toBeInTheDocument();
    expect(screen.getByText("Working…")).toBeInTheDocument();
  });

  it("shows the error label when state is error", () => {
    render(
      <AgentProgressCard
        icon="👩‍💻"
        name="Aryabhata"
        role="Financial Analyst"
        description="Screens the market against your goal."
        variant="analyst"
        state="error"
      />,
    );
    expect(screen.getByText("Stopped here")).toBeInTheDocument();
  });

  it("numbers the backtester as the third of four steps", () => {
    render(
      <AgentProgressCard
        icon="query_stats"
        name="Ramanujan"
        role="Backtest Analyst"
        description="Tests the portfolio against five years of history."
        variant="backtester"
        state="pending"
      />,
    );
    expect(screen.getByText("III")).toBeInTheDocument();
  });
});
