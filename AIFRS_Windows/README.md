# AIFRS for Windows

Screens Indian stocks, ETFs and mutual funds against your goal and risk limits, builds an illustrative
portfolio, backtests it and writes a report. It can simulate a monthly investment (SIP) with a yearly
step-up, and shows the monthly amount that reached a target in the simulations. A target can be given in
today's rupees, and outcomes are shown in both future and today's rupees at an inflation rate you can change. Results are also shown after tax and costs, on stated assumptions and your choice of tax slab; this is not tax advice. A finished analysis can be asked "what if?" with sliders for the amounts, years and risk level, and no new download. An analysis can be saved as a plan, and later values checked against it: ahead, on track or behind. It runs on your own PC. Free and open source (Apache 2.0).

## Disclaimer

This is an AI-generated overview for information and education only. AIFRS computes its figures by fixed rules on your PC, and any commentary is written by the AI model you connect. It is not investment advice, a research report or a recommendation to buy, sell or hold any security under the regulations of the Securities and Exchange Board of India (SEBI). AIFRS and its contributors are not registered with SEBI as investment advisers or research analysts. AIFRS does not know your full financial situation. AI output and market data can be wrong, incomplete or out of date. Scores, illustrative portfolios, backtests and simulations are hypothetical, and past performance does not guarantee future results. Investments in securities are subject to market risks, including loss of capital. Consult a SEBI-registered investment adviser before investing.

## Install

You need 64-bit Windows 10 (1809 or later) or Windows 11. No administrator rights are needed.

1. Get `setup.exe` from the repository's [Releases page](https://github.com/abhikm04-svg/AI-FR-S_MVP/releases).
   If there is no release there, or you want a newer build, open the **Actions** tab, choose the latest
   successful "AIFRS Windows" run on the `develop` branch, and download the `aifrs-setup` artifact (GitHub
   asks you to sign in, and keeps it for 7 days).
2. Run it. **`setup.exe` is not code-signed**, so Windows SmartScreen will warn that the publisher is
   unknown: choose **More info**, then **Run anyway**. Only do this for a copy you got from this
   repository.
3. Start **AIFRS** from the Start menu. Read and acknowledge the disclaimer.

On first start it downloads ten years of mutual fund prices, which takes several minutes. Stocks can be
screened in the meantime; funds are included once the download has finished.

Close AIFRS before updating or uninstalling it; setup asks you to. Uninstalling leaves your runs and settings in `%LOCALAPPDATA%\AIFRS`; delete that folder to remove them.

## AI reports (optional)

Every figure and a basic report work without AI. To have a model write the commentary, open
**Settings** and either sign in with OpenRouter or paste your own key for Gemini, Claude, OpenAI or any
OpenAI-compatible service. **The provider may charge you**; AIFRS charges nothing. Keys are encrypted
with Windows for your account, and **Remove key** in Settings takes one off your PC (uninstalling does
not). To write a report, the figures of that analysis are sent to the provider
you chose.

## Your own portfolio (optional)

On the **Portfolio** screen, import a consolidated account statement (CAS) PDF from CAMS or KFintech (a
detailed one shows your own returns), NSDL or CDSL. It is read on your PC without AI; your PAN, name,
address, bank and folio details are not kept, and neither is the PDF or its password. You check what was
read before it is used, and can delete it at any time. The layouts have been tested with invented
statements only, so check the figures against your own.

## Interest and inflation rates

The app shows the repo rate, government bond yields and inflation with their dates and sources. Interest rates
come with the app, and you can type newer official figures; only inflation is downloaded, from the Ministry of
Statistics. Past years in a backtest are judged by the rates of their time, and results show your chance with
rates and inflation higher and lower. No rate is used to predict share prices.

## Fund overlap

A finished analysis shows how much its equity funds hold in common and the largest companies across funds
and shares. Holdings come from the monthly files of PPFAS and Tata mutual funds, the two houses checked whose
terms permit downloading them for personal use; other funds are shown as unknown.

For another house's fund, the app shows a link to that house's page. Download its monthly portfolio (`.xlsx`)
in your browser and open it in the app, from the results or under "Fund files"; it shows what it found and uses it only when you say so. The file is read on your PC.
The app never visits those pages itself.

## Where the data comes from

Your PC fetches prices directly from Yahoo Finance, NSE, AMFI and mfapi.in; nothing is redistributed by
this project. Some of these sites' terms restrict automated access (see "Data sources and their terms"
in [PLAN.md](PLAN.md)). Read them and decide whether your use is allowed. AIFRS is not affiliated with
or endorsed by any of them.

## Build from source

Needs Rust (MSVC toolchain), the .NET 10 SDK, Python 3 and Inno Setup 6.

```powershell
cd AIFRS_Windows
./scripts/build_windows.ps1     # makes dist\setup.exe
./scripts/test_installed.ps1    # installs it, drives the app, uninstalls it
```

## Tests

```bash
python scripts/gate.py          # every stage this system can run
```

`rust` needs `cargo-llvm-cov`; `memory` needs the nightly toolchain named in `scripts/gate.py` (and, on Linux,
`clang`); `audit` needs `cargo-audit`; `parity` needs `pip install -r ../backend/requirements.txt`; `windows`
(installer and app) needs Windows. The Rust code and `AIFRS.Core` also build and test on Linux. No test
may fail or be skipped. Design, decisions and status are in [PLAN.md](PLAN.md).
