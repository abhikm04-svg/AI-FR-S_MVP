import { render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { type StreamStatus, useAnalysisStream } from "../hooks/useAnalysisStream";
import { AnalysisRun } from "./AnalysisRun";

const mockNavigate = vi.fn();

vi.mock("react-router-dom", () => ({
  useParams: () => ({ sessionId: "session-1" }),
  useNavigate: () => mockNavigate,
  Link: ({ to, children }: { to: string; children: React.ReactNode }) => <a href={to}>{children}</a>,
}));

vi.mock("../hooks/useAnalysisStream", () => ({
  useAnalysisStream: vi.fn(),
}));

const stream = (overrides: Partial<StreamStatus>): StreamStatus => ({
  sessionStatus: "running",
  nodeStatus: null,
  failedStep: null,
  errorMessage: null,
  ...overrides,
});

describe("AnalysisRun", () => {
  beforeEach(() => {
    mockNavigate.mockClear();
    vi.mocked(useAnalysisStream).mockReset();
  });

  it("shows all four cards pending before the stream reports anything", () => {
    vi.mocked(useAnalysisStream).mockReturnValue(null);
    render(<AnalysisRun />);
    expect(screen.getAllByText("Waiting…")).toHaveLength(4);
  });

  it("marks the researcher card active once the graph starts researching", () => {
    vi.mocked(useAnalysisStream).mockReturnValue(stream({ nodeStatus: "researching" }));
    render(<AnalysisRun />);
    expect(screen.getAllByText("Working…")).toHaveLength(1);
  });

  it("moves to the backtester card after the analyst", () => {
    vi.mocked(useAnalysisStream).mockReturnValue(stream({ nodeStatus: "backtesting" }));
    render(<AnalysisRun />);
    expect(screen.getAllByText("Done")).toHaveLength(2);
    const bar = screen.getByRole("progressbar", { name: "Ramanujan working" });
    expect(bar.closest("[data-state]")).toHaveAttribute("data-state", "active");
    expect(screen.getByText("Ramanujan, the Backtest Analyst, is working.")).toHaveAttribute("aria-live", "polite");
  });

  it("navigates to the results page once the session completes", () => {
    vi.mocked(useAnalysisStream).mockReturnValue(stream({ sessionStatus: "completed", nodeStatus: "done" }));
    render(<AnalysisRun />);
    expect(mockNavigate).toHaveBeenCalledWith("/results/session-1");
  });

  it("shows the server's reason and flags the step where the run failed", () => {
    vi.mocked(useAnalysisStream).mockReturnValue(
      stream({
        sessionStatus: "failed",
        failedStep: "analyst",
        errorMessage: "No fund passed the goal screen. Try a longer horizon.",
      }),
    );
    render(<AnalysisRun />);
    expect(screen.getByRole("alert")).toHaveTextContent("No fund passed the goal screen. Try a longer horizon.");
    expect(screen.getByText(/Aryabhata/).closest("[data-state]")).toHaveAttribute("data-state", "error");
    expect(screen.getByRole("link", { name: /try again/i })).toHaveAttribute("href", "/");
  });

  it("falls back to a generic message when the failure has no reason", () => {
    vi.mocked(useAnalysisStream).mockReturnValue(stream({ sessionStatus: "failed" }));
    render(<AnalysisRun />);
    expect(screen.getByRole("alert")).toHaveTextContent("could not be completed");
  });
});
