AIFRS for Windows screens Indian stocks, ETFs and mutual funds against your goal and risk limits, builds an
illustrative portfolio, backtests it and writes a report. It runs on your own PC. Free and open source
(Apache 2.0).

> **Not investment advice.** Read this before you install:
>
> This is an AI-generated overview for information and education only. AIFRS computes its figures by fixed rules on your PC, and any commentary is written by the AI model you connect. It is not investment advice, a research report or a recommendation to buy, sell or hold any security under the regulations of the Securities and Exchange Board of India (SEBI). AIFRS and its contributors are not registered with SEBI as investment advisers or research analysts. AIFRS does not know your full financial situation. AI output and market data can be wrong, incomplete or out of date. Scores, illustrative portfolios, backtests and simulations are hypothetical, and past performance does not guarantee future results. Investments in securities are subject to market risks, including loss of capital. Consult a SEBI-registered investment adviser before investing.

## Since 0.2.0

- Where only gold passes the screen, the portfolio is still all gold, now with a plain warning beside it: gold prices can fall a lot, and debt or liquid mutual funds, or a mix of debt funds and gold, would be the safer choice, though they can lose money too.
- Where there is no debt to hold, gold may keep its share and the rest be left not invested, only when that gives a better simulated chance of reaching your target. The report says which was done.
- Fixed: equity stays within your risk level's limit when gold can be held and debt cannot.

## New in 0.2.0

- How holdings are chosen has changed. Each risk level now has a limit on equity; equity is split between large, mid and small companies; no one kind of equity fund takes more than a fifth; debt is spread across kinds of fund, with credit risk funds only at Aggressive or above; no shares are held for money needed within a year, and no sector or theme funds under five years. Gold is judged on its whole history. A risk range counts as its higher level. Saved analyses keep their figures.
- A new look: light or dark as Windows is set, its own icon and title bar. High contrast follows your Windows colours.
- Results begin with a suggested portfolio table, grouped into equity, debt and gold with subtotals. It is an illustrative mix worked out by fixed rules, not financial advice. Copied and saved reports start with it.
- The goal form asks for your goal and amounts first, folds assumptions into one line, shows each mistake under its own box and starts from your last choices.
- A run shows its step and the time passed, and can be cancelled.
- A saved plan shows the chance before and after tax and costs, each labelled; its chart reads in rupees and it takes dates like 31 Mar 2027.
- Amounts you type are written out with commas underneath.
- Dates read like 28 Dec 2026 whatever Windows' region is.
- History shows what each analysis was asked for. Narrow windows stack tables instead of cutting them off.
- Results open with the chance of reaching the goal, the typical outcome and the mix, and jump links to each section.
- Gains and losses are coloured as well as signed; tables have row lines and figures line up.
- The goal form uses the width of a large window.
- A run that stops says why and what to do, and each step shows whether it is waiting, working, done or stopped.
- The risk and return chart numbers its holdings and tells them apart by shape as well as colour.
- Fixed: "If rates or inflation change" showed the chance of the target as 1% or 0% instead of the real percentage.
- Fixed: unticking Gold now leaves gold and silver out; it is ticked to begin with.
- Fixed: a target no larger than the money put in is no longer shown as a 100% chance.
- Fixed: one fund no longer shows two different Sharpe ratios, and a price that barely moves shows none.
- Clearer: what the rebalancing figure does and does not count. A report written without AI no longer says AI wrote it.

## Updating

Close AIFRS, then run the new `setup.exe`. There is no need to uninstall first.

## Install

64-bit Windows 10 (1809 or later) or Windows 11. No administrator rights are needed.

1. Download `setup.exe` from this page.
2. Run it. **It is not code-signed**, so Windows SmartScreen warns that the publisher is unknown: choose
   **More info**, then **Run anyway**. Only do this for a copy downloaded from this page.
3. Start **AIFRS** from the Start menu, and read and acknowledge the disclaimer.

On first start it downloads ten years of mutual fund prices, which takes several minutes.

### Check the file

In PowerShell, `Get-FileHash .\setup.exe -Algorithm SHA256` must give:

    {sha256}

Built and tested from commit {commit}.

## What is in it

- Screening, an illustrative portfolio, backtests and goal simulations, with history of your runs
- Monthly investments with a yearly step-up, and goals in today's rupees
- Results after tax, exit loads and trading costs, on stated assumptions; this is not tax advice
- "What if?" sliders and goal check-ins
- Fund overlap, and importing your own portfolio from a CAS statement
- Dated interest rates and inflation
- Optional AI commentary from a provider you connect. **The provider may charge you**; AIFRS charges nothing.

## Known limits

- AI providers and the OpenRouter sign-in have been tested only against stand-ins. There is no "Sign in with
  ChatGPT".
- Importing a CAS statement has been tested only with invented statements. Check the figures against yours.
- Of fund houses' portfolio files, only real PPFAS and Tata files have been tried.
- Fund overlap does not cover ETFs or an imported portfolio.
- Some fund house links go to a home page, and not every link has been opened.
- Interest rates come with the app; only inflation updates by itself.
- Screens were checked from automated screenshots on a Windows test machine, at 100% display scaling only.

## Where the data comes from

Your PC fetches data directly from Yahoo Finance, NSE, AMFI and mfapi.in; inflation from the Ministry of
Statistics, and PPFAS's and Tata's portfolio files from those houses. Some of these sites' terms restrict
automated access; read them and decide whether your use is allowed. AIFRS is not affiliated with or
endorsed by any of them.
