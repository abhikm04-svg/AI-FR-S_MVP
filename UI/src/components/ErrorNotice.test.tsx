import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { ErrorNotice } from "./ErrorNotice";

describe("ErrorNotice", () => {
  it("announces the title and the error's message", () => {
    render(<ErrorNotice title="Couldn't load results" error={new Error("Session not found")} />);
    expect(screen.getByRole("alert")).toHaveTextContent("Couldn't load results");
    expect(screen.getByRole("alert")).toHaveTextContent("Session not found");
  });

  it("shows no detail for a non-Error value", () => {
    render(<ErrorNotice title="Couldn't load results" error="boom" />);
    expect(screen.getByRole("alert")).not.toHaveTextContent("boom");
  });

  it("offers a retry only when there is something to retry", async () => {
    const onRetry = vi.fn();
    const { rerender } = render(<ErrorNotice title="Failed" />);
    expect(screen.queryByRole("button", { name: "Try again" })).not.toBeInTheDocument();

    rerender(<ErrorNotice title="Failed" onRetry={onRetry} />);
    await userEvent.click(screen.getByRole("button", { name: "Try again" }));
    expect(onRetry).toHaveBeenCalledTimes(1);
  });
});
