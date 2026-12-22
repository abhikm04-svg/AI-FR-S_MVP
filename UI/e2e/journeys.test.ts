/// <reference types="node" />
/** The application as a person uses it, in a real browser. */
import { type Browser, type BrowserContext, chromium, type Page } from "playwright-core";
import { afterAll, beforeAll, describe, expect, it } from "vitest";

const base = process.env.E2E_BASE_URL as string;
// Uses the browser already on the machine: Edge on Windows, Chrome elsewhere.
const channel = process.env.E2E_BROWSER_CHANNEL ?? (process.platform === "win32" ? "msedge" : "chrome");

let browser: Browser;
let context: BrowserContext; // one investor: the two runs below share its history
let page: Page;
let homeUrl: string; // the first investor's report
const problems: string[] = [];

async function open(viewport: { width: number; height: number }, owner: BrowserContext = context) {
  const tab = await owner.newPage();
  await tab.setViewportSize(viewport);
  tab.on("pageerror", (error) => problems.push(error.message));
  tab.on("console", (message) => {
    if (message.type() === "error") problems.push(`${message.text()} ${message.location().url}`);
  });
  return tab;
}

interface Profile {
  goal: string;
  years: string;
  alsoGold?: boolean;
}

async function analyse(tab: Page, { goal, years, alsoGold }: Profile) {
  await tab.goto(base);
  await tab.getByLabel("Financial Goal").selectOption(goal);
  await tab.getByLabel("Time Horizon (years)").fill(years);
  await tab.getByLabel(/Capital to Deploy/).fill("1000000");
  if (alsoGold) await tab.getByRole("button", { name: "Gold/Commodities" }).click();
  await tab.getByRole("radio", { name: "Aggressive", exact: true }).click();
  await tab.getByRole("button", { name: /Analyze Market/ }).click();
  await tab.waitForURL(/\/results\//, { timeout: 90_000 });
  await tab.getByRole("heading", { name: "Final Investment Report" }).waitFor();
}

async function holdings(tab: Page) {
  const rows = tab.getByRole("region", { name: "Recommended portfolio" }).locator("tbody tr");
  await rows.first().waitFor();
  return rows.allInnerTexts();
}

function weightOf(rows: string[], assetClass: string): number {
  return rows
    .map((row) => row.split(/\t|\n/).map((cell) => cell.trim()))
    .filter((cells) => cells.includes(assetClass))
    .reduce((sum, cells) => sum + parseFloat(cells.find((cell) => cell.endsWith("%")) as string), 0);
}

const sideways = (tab: Page) =>
  tab.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);

const DESKTOP = { width: 1440, height: 900 };
const PHONE = { width: 390, height: 844 };

beforeAll(async () => {
  browser = await chromium.launch({ channel });
  context = await browser.newContext();
  page = await open(DESKTOP);
});

afterAll(async () => {
  await browser?.close();
});

describe("an investor", () => {
  let homeRows: string[];

  it("gets a full report for a house bought in two years", async () => {
    await analyse(page, { goal: "home_purchase", years: "2", alsoGold: true });
    homeUrl = page.url();
    homeRows = await holdings(page);

    await page.getByText("A thesis written by the fake language model.").waitFor();
    for (const name of ["Goal fit", "Recommended portfolio", "Will it reach your goal?", "Does the screen pick winners?"]) {
      expect(await page.getByRole("region", { name }).count(), name).toBe(1);
    }
    expect(await page.getByRole("region", { name: "Goal fit" }).innerText()).toContain("Buying a home · 2 years");
    // The price chart is fetched separately; it must actually draw lines.
    await page.locator(".recharts-line").first().waitFor();
    expect(weightOf(homeRows, "Debt")).toBeGreaterThan(60);
  });

  it("gets a different portfolio for retiring in twenty-five years", async () => {
    await analyse(page, { goal: "retirement", years: "25", alsoGold: true });
    const rows = await holdings(page);

    expect(weightOf(rows, "Equity")).toBeGreaterThan(weightOf(homeRows, "Equity") + 30);
    expect(weightOf(rows, "Debt")).toBeLessThan(weightOf(homeRows, "Debt") - 30);
    expect(rows).not.toEqual(homeRows);
  });

  it("finds both runs in the history and can reopen one", async () => {
    await page.getByRole("navigation", { name: "Primary" }).getByRole("link", { name: "History" }).click();
    await page.getByRole("heading", { name: "Past Runs" }).waitFor();
    expect(await page.locator("tbody tr").count()).toBe(2);

    await page.locator("tbody tr").filter({ hasText: "Buying a home" }).getByRole("link", { name: "View" }).click();
    await page.getByRole("heading", { name: "Final Investment Report" }).waitFor();
    expect(page.url()).toBe(homeUrl);
  });

  it("can read the report and use the form on a phone", async () => {
    const phone = await open(PHONE);
    for (const url of [homeUrl, base, `${base}/history`]) {
      await phone.goto(url);
      await phone.getByRole("navigation", { name: "Mobile" }).waitFor();
      await phone.locator("h1:visible").first().waitFor();
      expect(await sideways(phone), url).toBeLessThanOrEqual(0);
    }
    await phone.close();
  });

  it("cannot send an incomplete form", async () => {
    await page.goto(base);
    await page.getByLabel("Time Horizon (years)").fill("");
    await page.getByRole("alert").filter({ hasText: "between 0.5 and 50 years" }).waitFor();
    expect(await page.getByRole("button", { name: /Analyze Market/ }).isDisabled()).toBe(true);
  });

  it("is told why when nothing qualifies, instead of getting an empty report", async () => {
    await page.goto(base);
    // An emergency fund tolerates almost no volatility; gold alone can't meet that.
    for (const instrument of ["Stocks", "Mutual Funds/ETFs"]) {
      await page.getByRole("button", { name: instrument }).click();
    }
    await page.getByRole("button", { name: "Gold/Commodities" }).click();
    await page.getByLabel("Financial Goal").selectOption("emergency_fund");
    await page.getByRole("button", { name: /Analyze Market/ }).click();

    const alert = page.getByRole("alert");
    await alert.waitFor({ timeout: 90_000 });
    expect(await alert.innerText()).toMatch(/emergency/i);
    await alert.getByRole("link", { name: "Adjust your profile and try again" }).click();
    await page.getByRole("heading", { name: "Investor Profile Setup" }).waitFor();
  });

  it("ran all of that without a single browser error", () => {
    expect(problems).toEqual([]);
  });
});

describe("someone else", () => {
  it("cannot open another investor's report", async () => {
    const stranger = await browser.newContext();
    const tab = await stranger.newPage();
    await tab.goto(homeUrl);
    await tab.getByRole("alert").filter({ hasText: "Couldn't load this report" }).waitFor();
    await tab.goto(`${base}/history`);
    await tab.getByText(/No past analysis runs yet/).waitFor();
    await stranger.close();
  });
});
