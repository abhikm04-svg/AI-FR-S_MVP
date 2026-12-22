import { act, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("./App", () => ({ App: () => <p>the application</p> }));

describe("main", () => {
  beforeEach(() => vi.resetModules());

  it("mounts the application into #root", async () => {
    document.body.innerHTML = '<div id="root"></div>';
    await act(async () => {
      await import("./main");
    });
    expect(screen.getByText("the application")).toBeInTheDocument();
  });

  it("fails loudly when the page has no #root", async () => {
    document.body.innerHTML = "";
    await expect(import("./main")).rejects.toThrow("Root element not found");
  });
});
