import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { ReactNode } from "react";
import { MemoryRouter } from "react-router-dom";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { createSession, startRun } from "../lib/apiClient";
import { ProfileSetup } from "./ProfileSetup";

vi.mock("../lib/apiClient", () => ({
  createSession: vi.fn(),
  startRun: vi.fn(),
  getUserId: () => "test-user",
}));

function renderWithProviders(ui: ReactNode) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={client}>
      <MemoryRouter>{ui}</MemoryRouter>
    </QueryClientProvider>,
  );
}

describe("ProfileSetup", () => {
  beforeEach(() => vi.clearAllMocks());

  it("submit is disabled and an alert shows when no instruments are selected", async () => {
    const user = userEvent.setup();
    renderWithProviders(<ProfileSetup />);

    await user.click(screen.getByRole("button", { name: "Stocks" }));
    await user.click(screen.getByRole("button", { name: "Mutual Funds/ETFs" }));

    expect(screen.getByRole("alert")).toHaveTextContent("Select at least one investment type.");
    expect(screen.getByRole("button", { name: /Analyze Market/ })).toBeDisabled();
  });

  it("submitting creates a session and starts a run with the chosen profile", async () => {
    const user = userEvent.setup();
    vi.mocked(createSession).mockResolvedValue({ id: "session-1", thread_id: "t1", status: "pending" });
    vi.mocked(startRun).mockResolvedValue({ status: "started" });

    renderWithProviders(<ProfileSetup />);

    await user.click(screen.getByRole("button", { name: /Analyze Market/ }));

    await waitFor(() => expect(createSession).toHaveBeenCalledTimes(1));
    expect(createSession).toHaveBeenCalledWith(
      expect.objectContaining({
        instruments: ["Stocks", "Mutual Funds/ETFs"],
        risk: "Moderate",
        goal_type: "wealth_creation",
        horizon_years: 10,
      }),
    );
    await waitFor(() => expect(startRun).toHaveBeenCalledWith("session-1"));
  });

  it("sends the chosen goal, horizon in years and rupee amounts", async () => {
    const user = userEvent.setup();
    vi.mocked(createSession).mockResolvedValue({ id: "session-1", thread_id: "t1", status: "pending" });
    vi.mocked(startRun).mockResolvedValue({ status: "started" });

    renderWithProviders(<ProfileSetup />);

    await user.selectOptions(screen.getByLabelText("Financial Goal"), "home_purchase");
    await user.clear(screen.getByLabelText("Time Horizon (years)"));
    await user.type(screen.getByLabelText("Time Horizon (years)"), "2.5");
    await user.type(screen.getByLabelText(/Capital to Deploy/), "500000");
    await user.type(screen.getByLabelText(/Target Amount/), "700000");
    await user.click(screen.getByRole("button", { name: /Analyze Market/ }));

    await waitFor(() => expect(createSession).toHaveBeenCalledTimes(1));
    expect(createSession).toHaveBeenCalledWith(
      expect.objectContaining({
        goal_type: "home_purchase",
        horizon_years: 2.5,
        capital: 500000,
        target_amount: 700000,
      }),
    );
  });

  it.each(["0", "0.4", "51", ""])("a horizon of %j is rejected before anything is sent", async (value) => {
    const user = userEvent.setup();
    renderWithProviders(<ProfileSetup />);

    await user.clear(screen.getByLabelText("Time Horizon (years)"));
    if (value) await user.type(screen.getByLabelText("Time Horizon (years)"), value);

    expect(screen.getByRole("alert")).toHaveTextContent("between 0.5 and 50 years");
    expect(screen.getByRole("button", { name: /Analyze Market/ })).toBeDisabled();
    expect(createSession).not.toHaveBeenCalled();
  });

  it("a non-positive capital or target amount is rejected", async () => {
    const user = userEvent.setup();
    renderWithProviders(<ProfileSetup />);

    await user.type(screen.getByLabelText(/Capital to Deploy/), "0");

    expect(screen.getByRole("alert")).toHaveTextContent("greater than zero");
    expect(screen.getByRole("button", { name: /Analyze Market/ })).toBeDisabled();
  });

  it("a risk range running from high to low is rejected", async () => {
    const user = userEvent.setup();
    renderWithProviders(<ProfileSetup />);

    await user.click(screen.getByLabelText("Allow Range Selection"));
    await user.selectOptions(screen.getByLabelText("From"), "Aggressive");

    expect(screen.getByRole("alert")).toHaveTextContent("lower risk level to the higher");
    expect(screen.getByRole("button", { name: /Analyze Market/ })).toBeDisabled();
  });

  it("shows the server's message when the session cannot be created", async () => {
    const user = userEvent.setup();
    vi.mocked(createSession).mockRejectedValue(new Error("risk: Value error, unknown risk level"));
    renderWithProviders(<ProfileSetup />);

    await user.click(screen.getByRole("button", { name: /Analyze Market/ }));

    expect(await screen.findByRole("alert")).toHaveTextContent("unknown risk level");
    expect(startRun).not.toHaveBeenCalled();
  });

  it("switching to range selection sends a [start, end] risk tuple", async () => {
    const user = userEvent.setup();
    vi.mocked(createSession).mockResolvedValue({ id: "session-1", thread_id: "t1", status: "pending" });
    vi.mocked(startRun).mockResolvedValue({ status: "started" });

    renderWithProviders(<ProfileSetup />);

    await user.click(screen.getByLabelText("Allow Range Selection"));
    await user.click(screen.getByRole("button", { name: /Analyze Market/ }));

    await waitFor(() => expect(createSession).toHaveBeenCalledTimes(1));
    expect(createSession).toHaveBeenCalledWith(
      expect.objectContaining({ risk: ["Conservative", "Moderate"] }),
    );
  });
});

describe("ProfileSetup choices", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.mocked(createSession).mockResolvedValue({ id: "session-1", thread_id: "t1", status: "pending" });
    vi.mocked(startRun).mockResolvedValue({ status: "started" });
  });

  const submit = () => screen.getByRole("button", { name: /Analyze Market/ });
  const sent = async () => {
    await waitFor(() => expect(createSession).toHaveBeenCalledTimes(1));
    return vi.mocked(createSession).mock.calls[0][0];
  };

  it("sends the instruments, risk level and return that were picked", async () => {
    const user = userEvent.setup();
    renderWithProviders(<ProfileSetup />);

    await user.click(screen.getByRole("button", { name: "Gold/Commodities" }));
    await user.click(screen.getByRole("radio", { name: "Aggressive" }));
    await user.selectOptions(screen.getByLabelText("Target Return (CAGR %)"), "30+");
    await user.click(submit());

    expect(await sent()).toMatchObject({
      instruments: ["Stocks", "Mutual Funds/ETFs", "Gold/Commodities"],
      risk: "Aggressive",
      target_return: "30+",
    });
  });

  it("sends the upper end of a chosen risk range", async () => {
    const user = userEvent.setup();
    renderWithProviders(<ProfileSetup />);

    await user.click(screen.getByLabelText("Allow Range Selection"));
    await user.selectOptions(screen.getByLabelText("To"), "Very Aggressive");
    await user.click(submit());

    expect((await sent()).risk).toEqual(["Conservative", "Very Aggressive"]);
  });

  it.each([
    [/Capital to Deploy/, "200000000000"],
    [/Target Amount/, "2000000000000"],
  ])("rejects an amount above the limit in %s", async (field, value) => {
    const user = userEvent.setup();
    renderWithProviders(<ProfileSetup />);

    await user.type(screen.getByLabelText(field), value);

    expect(screen.getByRole("alert")).toHaveTextContent("Amount is too large");
    expect(submit()).toBeDisabled();
  });

  it("sends nothing if an invalid form is submitted anyway", () => {
    const { container } = renderWithProviders(<ProfileSetup />);
    fireEvent.change(screen.getByLabelText("Time Horizon (years)"), { target: { value: "99" } });

    fireEvent.submit(container.querySelector("form") as HTMLFormElement);

    expect(createSession).not.toHaveBeenCalled();
  });

  it("shows that the analysis is starting and can't be sent twice", async () => {
    vi.mocked(createSession).mockReturnValue(new Promise(() => {}));
    const user = userEvent.setup();
    renderWithProviders(<ProfileSetup />);

    await user.click(submit());

    expect(await screen.findByRole("button", { name: "Starting…" })).toBeDisabled();
  });
});
