import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router-dom";
import { describe, expect, it, vi } from "vitest";
import { App } from "./App";

vi.mock("./routes/ProfileSetup", () => ({ ProfileSetup: () => <p>profile page</p> }));
vi.mock("./routes/AnalysisRun", () => ({ AnalysisRun: () => <p>analysis page</p> }));
vi.mock("./routes/Results", () => ({ Results: () => <p>results page</p> }));
vi.mock("./routes/History", () => ({ History: () => <p>history page</p> }));

function renderAt(path: string) {
  return render(
    <MemoryRouter initialEntries={[path]}>
      <App />
    </MemoryRouter>,
  );
}

describe("App routing", () => {
  it.each([
    ["/", "profile page"],
    ["/analysis/abc", "analysis page"],
    ["/results/abc", "results page"],
    ["/history", "history page"],
  ])("renders %s", (path, text) => {
    renderAt(path);
    expect(screen.getByText(text)).toBeInTheDocument();
  });

  it("offers the same destinations in the desktop sidebar and the mobile bar", () => {
    renderAt("/");
    for (const label of ["Primary", "Mobile"]) {
      const nav = screen.getByRole("navigation", { name: label });
      expect(within(nav).getByRole("link", { name: /Profile/ })).toHaveAttribute("href", "/");
      expect(within(nav).getByRole("link", { name: /History/ })).toHaveAttribute("href", "/history");
    }
  });

  it("navigates from the mobile bar", async () => {
    renderAt("/");
    const mobile = screen.getByRole("navigation", { name: "Mobile" });
    await userEvent.click(within(mobile).getByRole("link", { name: /History/ }));
    expect(screen.getByText("history page")).toBeInTheDocument();
  });
});
