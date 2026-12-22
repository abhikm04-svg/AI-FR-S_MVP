/// <reference types="node" />
/**
 * The live test: the real application against the real services -- NSE, Yahoo
 * Finance, the fund prices in the local database and Gemini -- driven the way a
 * person drives it. Nothing here is faked, so it checks what the fakes cannot:
 * that the data sources still answer the way the code expects, that the figures
 * are sane on real prices, and that the Gemini key and model still work.
 *
 * It depends on third-party uptime, so it is opt-in: `python -m backend.testing.gate live`.
 */
import { type Browser, type BrowserContext, chromium, type Page } from "playwright-core";
import { afterAll, beforeAll, describe, expect, it } from "vitest";

const base = process.env.E2E_BASE_URL as string;
const api = process.env.E2E_API_URL as string;
const investor = process.env.E2E_USER_ID as string;
// Uses the browser already on the machine: Edge on Windows, Chrome elsewhere.
const channel = process.env.E2E_BROWSER_CHANNEL ?? (process.platform === "win32" ? "msedge" : "chrome");

const RUN_TIMEOUT_MS = 12 * 60_000; // a real run takes about a minute; this is for a slow NSE
const LONG_RUN_RETURN_PCT: Record<string, number> = { equity: 11, debt: 6.5, gold: 8 }; // analysis/goals.py

interface Position {
  ticker: string;
  name: string;
  instrument_type: string;
  asset_class: string;
  weight_pct: number;
}
interface Report {
  status: string;
  error_message: string | null;
  final_thesis: string;
  analyzed_metrics: { ticker: string; thematic: boolean }[];
  goal_assessment: { warnings: string[] };
  portfolio: Position[];
  backtest: {
    benchmark_label: string;
    portfolio: { max_drawdown_pct: number };
    goal_outcome: { assumed_return_pct: number };
    out_of_sample: { periods: number; portfolio: { max_drawdown_pct: number } } | null;
    screen_validation: unknown;
    limitations: string[];
  };
}

let browser: Browser;
let context: BrowserContext;
const problems: string[] = [];
const reports: Record<string, Report> = {};

async function open(): Promise<Page> {
  const tab = await context.newPage();
  await tab.setViewportSize({ width: 1440, height: 900 });
  tab.on("pageerror", (error) => problems.push(error.message));
  tab.on("console", (message) => {
    if (message.type() === "error") problems.push(`${message.text()} ${message.location().url}`);
  });
  return tab;
}

/** Fills in the form for a goal, waits for the real run to finish and returns its report. */
async function analyse(tab: Page, goal: string, years: string): Promise<Report> {
  await tab.goto(base);
  await tab.getByLabel("Financial Goal").selectOption(goal);
  await tab.getByLabel("Time Horizon (years)").fill(years);
  await tab.getByLabel(/Capital to Deploy/).fill("1000000");
  await tab.getByRole("button", { name: "Gold/Commodities" }).click();
  await tab.getByRole("radio", { name: "Aggressive", exact: true }).click();
  await tab.getByRole("button", { name: /Analyze Market/ }).click();

  const deadline = Date.now() + RUN_TIMEOUT_MS;
  while (!/\/results\//.test(tab.url())) {
    if (await tab.getByRole("alert").count()) {
      throw new Error(`The ${goal} run failed: ${await tab.getByRole("alert").first().innerText()}`);
    }
    if (Date.now() > deadline) throw new Error(`The ${goal} run was still going after ${RUN_TIMEOUT_MS / 60_000} minutes`);
    await new Promise((done) => setTimeout(done, 2000));
  }
  await tab.getByRole("heading", { name: "Final Investment Report" }).waitFor();
  await tab.locator(".recharts-line").first().waitFor({ timeout: 90_000 }); // the price chart is fetched separately

  const response = await fetch(`${api}/api/sessions/${tab.url().split("/").pop()}`, { headers: { "X-User-Id": investor } });
  return (await response.json()) as Report;
}

const weightOf = (report: Report, assetClass: string) =>
  report.portfolio.filter((p) => p.asset_class === assetClass).reduce((sum, p) => sum + p.weight_pct, 0);

beforeAll(async () => {
  browser = await chromium.launch({ channel });
  context = await browser.newContext();
  // The server removes whatever this investor created when it stops.
  await context.addInitScript((id) => localStorage.setItem("finagents.user_id", id), investor);
});

afterAll(async () => {
  await browser?.close();
});

describe("an investor using the real services", () => {
  let page: Page;

  beforeAll(async () => {
    page = await open();
  });

  it("gets a report for a house bought in two years", async () => {
    reports.home = await analyse(page, "home_purchase", "2");
    expect(reports.home.status).toBe("completed");
    expect(weightOf(reports.home, "debt")).toBeGreaterThan(60);
  });

  it("gets a different, equity-led portfolio for retiring in twenty-five years", async () => {
    reports.retirement = await analyse(page, "retirement", "25");
    expect(reports.retirement.status).toBe("completed");
    expect(weightOf(reports.retirement, "equity")).toBeGreaterThan(weightOf(reports.home, "equity") + 30);
    const tickers = (report: Report) => report.portfolio.map((p) => p.ticker).sort();
    expect(tickers(reports.retirement)).not.toEqual(tickers(reports.home));
  });

  it.each(["home", "retirement"])("builds a sound %s portfolio from the real data", (goal) => {
    const report = reports[goal];
    expect(report, "the report above must have been produced").toBeDefined();
    const names = report.portfolio.map((p) => p.name);

    expect(report.portfolio.reduce((sum, p) => sum + p.weight_pct, 0)).toBeCloseTo(100, 0);
    // Funds that cannot sit in a goal portfolio are left out.
    expect(names.filter((name) => /\b(fixed maturity|fixed term|FMP|interval|closed[- ]?ended)\b/i.test(name))).toEqual([]);

    // At most two single stocks or sector funds, each capped at 10%.
    const thematic = new Set(report.analyzed_metrics.filter((m) => m.thematic).map((m) => m.ticker));
    const satellites = report.portfolio.filter((p) => p.instrument_type === "Stocks" || thematic.has(p.ticker));
    expect(satellites.length).toBeLessThanOrEqual(2);
    expect(Math.max(0, ...satellites.map((p) => p.weight_pct))).toBeLessThanOrEqual(10.01);

    // The simulation never assumes more than the long-run return of the mix.
    const ceiling = report.portfolio.reduce((sum, p) => sum + (p.weight_pct / 100) * LONG_RUN_RETURN_PCT[p.asset_class], 0);
    expect(report.backtest.goal_outcome.assumed_return_pct).toBeLessThanOrEqual(ceiling + 0.05);

    const { backtest } = report;
    expect(backtest.benchmark_label).not.toBe("");
    expect(backtest.screen_validation).not.toBeNull();
    expect(backtest.out_of_sample?.periods).toBeGreaterThanOrEqual(2);
    expect(backtest.limitations.join(" ")).toMatch(/only funds and stocks that exist today/i); // the survivorship caveat
    // The NIFTY 500 list loaded, so individual stocks were really considered.
    expect(report.goal_assessment.warnings.filter((w) => /could not be loaded/i.test(w))).toEqual([]);
  });

  it("does not show a house-buyer's debt portfolio falling like equity (unit changes are adjusted)", () => {
    expect(reports.home.backtest.portfolio.max_drawdown_pct).toBeGreaterThan(-5);
    expect(reports.home.backtest.out_of_sample?.portfolio.max_drawdown_pct).toBeGreaterThan(-5);
  });

  it("has a thesis written by Gemini, which needs a working key and model", () => {
    for (const goal of ["home", "retirement"]) {
      const thesis = reports[goal].final_thesis;
      expect(thesis.length, goal).toBeGreaterThan(200);
      expect(thesis, `${goal}: ${thesis.slice(0, 300)}`).not.toMatch(/commentary was unavailable/i);
    }
  });

  it("ran all of that without a single browser error", () => {
    expect(problems).toEqual([]);
  });
});
