import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { ErrorBoundary } from "./ErrorBoundary";

function Boom(): never {
  throw new Error("render failed");
}

describe("ErrorBoundary", () => {
  afterEach(() => {
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  });

  it("renders its children when nothing throws", () => {
    render(
      <ErrorBoundary>
        <p>fine</p>
      </ErrorBoundary>,
    );
    expect(screen.getByText("fine")).toBeInTheDocument();
  });

  it("replaces a crashed subtree with a recovery screen and logs the error", () => {
    const log = vi.spyOn(console, "error").mockImplementation(() => {});
    render(
      <ErrorBoundary>
        <Boom />
      </ErrorBoundary>,
    );
    expect(screen.getByRole("alert")).toHaveTextContent("Something went wrong");
    expect(screen.getByRole("button", { name: "Back to start" })).toBeInTheDocument();
    expect(log).toHaveBeenCalledWith("Unhandled UI error", expect.any(Error), expect.any(String));
  });

  it("goes back to the start page from the recovery screen", async () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    const assign = vi.fn();
    vi.stubGlobal("location", { assign });
    render(
      <ErrorBoundary>
        <Boom />
      </ErrorBoundary>,
    );
    await userEvent.click(screen.getByRole("button", { name: "Back to start" }));
    expect(assign).toHaveBeenCalledWith("/");
  });
});
