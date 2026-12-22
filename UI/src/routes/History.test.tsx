import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router-dom";
import { describe, expect, it, vi } from "vitest";
import { useSessionList } from "../hooks/useSessions";
import { History } from "./History";

vi.mock("../hooks/useSessions", () => ({
  useSessionList: vi.fn(),
}));

describe("History", () => {
  it("says it is loading before the list arrives", () => {
    vi.mocked(useSessionList).mockReturnValue({ data: undefined, isLoading: true } as never);
    render(<History />, { wrapper: MemoryRouter });
    expect(screen.getByText("Loading history…")).toBeInTheDocument();
  });

  it("shows an empty state when there are no sessions", () => {
    vi.mocked(useSessionList).mockReturnValue({ data: [], isLoading: false } as never);
    render(<History />, { wrapper: MemoryRouter });
    expect(screen.getByText(/No past analysis runs yet/)).toBeInTheDocument();
  });

  it("shows the error and lets the user retry when the list can't be loaded", async () => {
    const refetch = vi.fn();
    vi.mocked(useSessionList).mockReturnValue({
      data: undefined,
      isLoading: false,
      isError: true,
      error: new Error("Failed to fetch"),
      refetch,
    } as never);
    render(<History />, { wrapper: MemoryRouter });
    expect(screen.getByRole("alert")).toHaveTextContent("Couldn't load your past runs");
    expect(screen.getByRole("alert")).toHaveTextContent("Failed to fetch");
    expect(screen.queryByText(/No past analysis runs yet/)).not.toBeInTheDocument();

    await userEvent.click(screen.getByRole("button", { name: "Try again" }));
    expect(refetch).toHaveBeenCalledTimes(1);
  });

  it("sends an unfinished or failed run back to its progress page", () => {
    vi.mocked(useSessionList).mockReturnValue({
      data: [
        { id: "s2", thread_id: "t2", goal: "Retirement", status: "failed", created_at: "2026-01-01T00:00:00Z" },
      ],
      isLoading: false,
    } as never);
    render(<History />, { wrapper: MemoryRouter });
    expect(screen.getByRole("link", { name: "View" })).toHaveAttribute("href", "/analysis/s2");
  });

  it("lists past sessions with a link to their results", () => {
    vi.mocked(useSessionList).mockReturnValue({
      data: [
        {
          id: "s1",
          thread_id: "t1",
          goal: "Wealth Creation",
          status: "completed",
          created_at: "2026-01-01T00:00:00Z",
        },
      ],
      isLoading: false,
    } as never);
    render(<History />, { wrapper: MemoryRouter });
    expect(screen.getByText("Wealth Creation")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "View" })).toHaveAttribute("href", "/results/s1");
  });
});
