# AIFRS for Windows: plan and status

A native Windows version of FinAgents India (the Python `backend/` + React `UI/` in this repo, which
this folder does not modify). Installed with `setup.exe`, started with `AIFRS.exe`.

## Status

_Updated at every milestone. Newest first._

| Milestone | State |
|---|---|
| M0 Plan | done |
| M1 Thin slice green in Windows CI (stub backend, window, setup.exe, install + launch check) | **done** (26 Dec 2026, all CI jobs green) |
| M2 Data sources, SQLite, ingestion | **done**: NSE, Yahoo, AMFI and mfapi answered a plain client from a Windows runner (live probe, 26 Dec 2026) |
| M3 Analysis and backtest with parity fixtures | done: goals, screen, backtest, simulation, walk-forward, out-of-sample match Python |
| M4 Pipeline, API, LLM providers, settings | done: run pipeline, history, limits, providers, encrypted keys, OpenRouter sign-in, disclaimer in every report. **ChatGPT sign-in is not built** (needs the user, see below) |
| M5 All screens | done: first run, profile, progress, results with native charts, history, settings, about; driven in the installed app by Windows CI |
| M6 Full gate and README | done: every CI job green (26 Dec 2026), README, third-party notices, data-source terms recorded |

"Done" means the gate passes against stand-ins for the outside services. Not checked: how the screens
look, sign-in and AI providers against the real services, and saving a report through the file dialog
(it writes the same text as "Copy report", which is tested).

The web app's Cancel, Share and Export PDF buttons were disabled placeholders and are not carried over.

## New features (asked for on 27 Dec 2026)

One at a time, each in its own pull request into `develop`, started only after the one before is merged
with CI green and no open review finding. The Python app has none of these, so they are checked against
worked examples and closed-form results, and a run that uses none of the new inputs gives the same figures.
Phase 8 is the exception, on purpose: a new analysis in the app uses dated interest rates and inflation, so
some figures differ from the web app's with no new input (see "Deliberate differences"). Only a run without
rates, as in the parity tests, is unchanged.

| Feature | State |
|---|---|
| 1 Monthly SIPs with a yearly step-up, and the monthly amount needed for a target | **done** (merged 27 Dec 2026, CI on develop green) |
| 2 Inflation-adjusted goals | **done** (merged 27 Dec 2026, CI on develop green) |
| 3 Tax, exit loads and trading costs | **done** (merged 27 Dec 2026) |
| 4 "What if" sliders | **done** (merged 27 Dec 2026) |
| 5 Goal check-ins | **done** (merged 27 Dec 2026) |
| 6 Fund overlap | **done** (merged 27 Dec 2026): PPFAS and Tata download automatically; other houses' files you download and open. 6.b (every source's terms read in full) is only done in part |
| 7 Import your own portfolio from a CAS statement | **done** (merged 27 Dec 2026); only invented statements have been read |
| 8 Current interest and inflation rates | **done** (merged 27 Dec 2026) |

Every phase of the plan is now in `develop`. What is left is the plan's final step, **Release** (see "Needs
the user"), and the items listed there.

The phase plan the user reviews is a Claude Doc ("AIFRS Windows: plan for features 1 to 6"); each
phase's stories and tasks are copied here as its pull request starts.

### Phase 1: monthly SIPs with a yearly step-up

Stories: **1.1** enter a monthly SIP and yearly step-up (works with or without a starting amount, bad
amounts explained, old analyses still open). **1.2** see the chance of the goal with the SIP (total put
in, poor, typical and good outcomes, chance of ending below what was put in). **1.3** see the monthly
amount a target needs, at both levels, and re-running with it gives that chance. **1.4** see how each
month's SIP splits across the portfolio, adding up exactly.

A task is ticked when done and tested; the installed-app test (1.h) runs only in Windows CI, and this
pull request is not merged unless it passes there.

- [x] 1.a Request, checks and saved session; old sessions read as "no SIP"
- [x] 1.b Contributions on the same random paths; a run without a SIP is unchanged
- [x] 1.c SIP needed worked out from the simulated paths
- [x] 1.d Timing stated: start of each month, stepped up every 12 months
- [x] 1.e Form fields, results cards and SIP split
- [x] 1.f SIP facts in the AI prompt, basic report, copy and save
- [x] 1.g Tests against the SIP formula, zero return, zero step-up, SIP only, longest horizon
- [x] 1.h SIP analysis from form to report in the installed app

The monthly amount is in whole rupees so that the split can add up exactly; the amounts worked back are
rounded up to the next rupee. The simulation covers at most 40 years.

### Phase 2: inflation-adjusted goals

Stories: **2.1** say the target is in today's rupees (the form shows the future amount first, and the chance
uses it). **2.2** see and change the inflation rate (default with official source and date; an education goal
can use another). **2.3** see poor, typical and good outcomes in both future and today's rupees.

The user marked the planned choice "Aligned": a target is in future rupees unless they tick the box, with
the other figure shown beside it.

- [x] 2.a Official inflation figures, source and date recorded (below)
- [x] 2.b The choice and the rate in the request, checks and saved session
- [x] 2.c Target inflated before the simulation, outcomes converted back
- [x] 2.d The monthly amount needed uses the inflated target
- [x] 2.e Future amount live in the form, both values in the results
- [x] 2.f Assumption in the limitations, AI prompt, basic report, copy and save
- [x] 2.g Hand-worked examples, 0% changes nothing, part-years, SIP with inflation
- [x] 2.h A today's-rupees goal in the installed app

**The default rate, 4% a year:** the Government of India's consumer price inflation target (tolerance 2% to
6%) for 1 April 2026 to 31 March 2031, notification S.O. 1580(E) of 25 March 2026. Read as web search
results on 27 December 2026
([RBI Bulletin](https://www.rbi.org.in/scripts/bs_viewbulletin.aspx?Id=24174),
[Gazette copy](https://gazettetracker.com/g/CG-DL-E-25032026-271285)); the pages themselves could not be
opened from the build machine, whose network blocks them. It is a target, not a forecast, and the app says
so. Current inflation is higher: consumer prices rose 6.17% in the year to November 2026 (MoSPI,
provisional, released 14 December 2026), also read through search results
([PIB release](https://pib.gov.in/PressReleasePage.aspx?PRID=2349348), not openable from here; [Tribune
report](https://www.tribuneindia.com/news/business/cpi-inflation-climbs-to-6-17-in-november-highest-since-october-2024)).
The form shows both figures; phase 8 is to keep such rates current. No separate education rate is preset: the latest official education figures seen (CPI, mid 2026, about
3.5% to 4.25%) are not what fees have been known to rise by, and no reliable official figure for that was
found, so the rate is the person's to change.

The formula is `target x (1 + rate)^years`, over the years simulated (at most 40). A rupee-amount target
typed in today's rupees is the only input inflation changes: returns, outcomes in future rupees and every
figure of a run without it are as before. A return target (percent a year) stays a nominal one.

### Phase 3: tax and costs

Stories: **3.1** see the goal outcome before and after tax and costs, side by side, with tax and costs
apart. **3.2** see what yearly rebalancing costs. **3.3** see and change the assumptions, each rate with
its source and date. **3.4** be warned when the rules are older than the current tax year.

The doc's "Your change" column was empty for this phase, so the planned choice stands: you choose your
slab, and until then the highest (30%) is used and labelled.

- [x] 3.a Current rules read and recorded (below; official pages could not be opened)
- [x] 3.b Exit loads: no free official source found, so one labelled, editable assumption
- [x] 3.c All rates in one dated table (`backend/src/backtest/tax.rs`)
- [x] 3.d Purchase dates and costs first in, first out; each instalment's age at the final sale
- [x] 3.e Tax and costs on yearly rebalancing and the final withdrawal
- [x] 3.f Slab choice, before and after view, assumptions list
- [x] 3.g The "not modelled" limitation rewritten when the view is on; AI prompt updated
- [x] 3.h Hand-worked cases; zero rates equal the before figures
- [x] 3.i An after-tax analysis in the installed app

**Rules used, tax year 2026-27**, read on 27 December 2026 through web search results. The Income Tax
Department's, SEBI's and most exchange pages cannot be opened from the build machine, so these are from
secondary guides and are not verified against the Acts:

| Rule | Value | Read at |
|---|---|---|
| Listed shares, equity funds: held 12 months or less | 20% | [Value Research](https://www.valueresearchonline.com/learn/stocks/ltcg-stcg-tax-stock-gains-fy-2026-27/), [TaxGuru](https://taxguru.in/income-tax/taxation-securities-assessment-year-2026-27.html) |
| Held longer | 12.5% above ₹1.25 lakh a year | the same |
| Cess; most surcharge on these gains | 4%; 15% | the same |
| Debt funds bought since April 2023 | slab rate | [TaxGuru](https://taxguru.in/income-tax/taxation-securities-assessment-year-2026-27.html) |
| Gold ETF over 12 months; gold fund over 24 | 12.5%, else slab | [TaxGuru](https://taxguru.in/income-tax/gold-etf-gold-mutual-fund-physical-gold-taxed-tax-year-2026-27.html); older pages say gold funds are taxed at slab |
| Securities transaction tax | delivery shares 0.1% each way; equity fund and ETF sales 0.001% | [Bajaj Finserv](https://www.bajajfinserv.in/securities-transaction-tax) |
| Stamp duty on buying | funds 0.005%; delivery shares 0.015% | [Bajaj Finserv](https://www.bajajfinserv.in/investments/stamp-duty-on-mutual-funds), [NSE](https://www.nseindia.com/static/invest/first-time-investor-stamp-duty-charges-taxes) |

**Assumptions with no source**, which the person can change: exit load 1% on equity funds sold within 12
months; trading cost 0.1% of each share or ETF trade.

**How it is computed.** The backtest's rebalancing is replayed lot by lot: with nothing to pay, with
costs, and with costs and tax; the yearly difference gives the rebalancing line. Separately, each
simulated future is followed lot by lot, first in, first out: every purchase of every holding, the yearly
rebalancing and its tax, and the sale of everything at the end, where each lot's own age and cost decide
its tax. Each month the holdings together return what the simulated portfolio did, shared among them as
their returns over the tested years compare. With every rate at zero this equals the before figures.
Poor, typical and good columns are percentiles of each set of futures, and costs and tax are the
differences between them.

**Simplifications, stated in the app:** no losses carried to later years; no low-income rebates;
grandfathered purchases and overseas funds are not treated differently; holdings keep the relative
returns they had over the tested years; the simulated outcomes apply the yearly exemption, while the backtest's rebalancing line applies it
only when a starting capital is given; the monthly amounts needed for a target are before tax. The backtest, benchmark and out-of-sample figures stay before tax.

### Phase 4: what-if sliders

Stories: **4.1** sliders for the starting amount, monthly amount, step-up and years, answered within half a
second, showing exactly the report's numbers until moved. **4.2** change the risk level with the same
holdings. **4.3** turn a what-if into a full analysis; the original report is never overwritten.

- [x] 4.a Monthly returns saved with every new analysis (per holding, from which each class follows)
- [x] 4.b A what-if request over the saved returns and the same random paths, with no download
- [x] 4.c The mix rebuilt for a lower risk level
- [x] 4.d Older analyses: risk slider disabled, with the reason
- [x] 4.e Sliders with keyboard and screen-reader support; overtaken answers dropped
- [x] 4.f Inflation, tax and costs applied as in the report
- [x] 4.g Equality with the report, more money never lowering the chance, slider limits, response time
- [x] 4.h Every slider moved in the installed app

**A rule this phase had to decide.** The plan says a risk level changes the equity, debt and gold shares
"within the goal's limits", but in this engine (as in the web app) the risk level only limits which
holdings qualify; the shares come from the goal and the years. So: each level below the one the analysis
used keeps three quarters of the equity and moves the rest to the debt holdings (gold if there is no
debt); higher levels keep the goal's mix, because the goal is the most it allows. Change the rule if you
want something else. Moving the years keeps the mix too, and the screen says a full analysis may choose
differently. The half-second is for usual horizons: the after-tax replay is shared among the processor's
threads, and 40 years with a monthly amount can take longer on a slow PC. The gate times a 25-year answer
with eight holdings in an optimised build.

Phase 9 replaced the three-quarters rule: a risk level now has its own equity limit, and the slider moves
equity to it, never past the goal's own share.

Analyses made before this phase have no saved returns: their other sliders use the rounded curve stored
with the report (close, not exact), and after-tax figures are not recomputed for them.

### Phase 5: goal check-ins

Stories: **5.1** save a finished analysis as a named plan that stays after a restart and an update. **5.2**
record what the investments are worth (date, value, amount put in), and correct or delete an entry. **5.3**
see ahead, on track or behind, the chance from today, and the rule. **5.4** progress against the plan's
poor-to-good range, as a chart and as text. **5.5** a reminder on opening six months after the last entry,
which can be turned off.

- [x] 5.a Tables for plans and entries, added to existing databases without touching their data
- [x] 5.b The plan's expected range saved for each month
- [x] 5.c The chance recalculated from a value, the months left and the plan's monthly amount
- [x] 5.d The on-track rule as one tested function
- [x] 5.e Plans list, entry form, progress chart and reminder
- [x] 5.f Wording checked against the no-advice rule; disclaimer shown
- [x] 5.g Each side of the rule, a passed goal date, several entries on one day, upgrade from the old database
- [x] 5.h Save a plan, add two check-ins and reopen the installed app

**The rule.** On track when the chance from the latest value is within 5 percentage points of the chance the
plan started with (decision 5); ahead above that, behind below it. The plan is silent on "ahead", so it
mirrors "behind". After the goal date it only says whether the value reaches the target.

Choices made here: the "current monthly amount" is the plan's own, stepped up on the plan's anniversaries
(months are counted whole); a plan needs a target and money invested; chances and ranges are before tax and
costs, because an entry says nothing about purchase dates; the plan's range ends exactly on the report's
poor, typical and good figures; an entry cannot be dated before the analysis or after today. An entered
value is taken to include that month's investment, so it is not added again (the screen says so); the running
month's growth is still counted in full. A goal date passed with no entry since says so.

### Phase 6: fund overlap, step 1 (sources)

- [x] 6.a Possible sources listed
- [ ] 6.b Terms, coverage, format, frequency and failures recorded for each: **only in part**, see below
- [x] 6.c A sample checked against a factsheet: done in step 2, see "6.c, real files" below
- [x] 6.d Options recorded; stopped for your decision

Read on 27 December 2026 as **search results only**. The network of the build sessions refuses AMFI's, the
fund houses' and the holdings services' sites, so no terms page below was read in full. Only the GitHub
project's own page was opened.

What is established: the rules require each fund house to publish every scheme's month-end portfolio, with
ISINs, as a spreadsheet on its own site and AMFI's within 10 days
([SBI MF's scheme document](https://portal.amfiindia.com/spages/9144.pdf) and fund-house notices citing
SEBI's master circular of 20 March 2026). AMFI's page is reported to link to each fund house's site rather
than hold the files.

| Source | Terms, as far as seen | Coverage, format, updates | How it fails |
|---|---|---|---|
| Fund houses' files, downloaded by the app | Differ per house; none read in full. SBI MF's reportedly allows personal downloads and bars other reuse without written permission; nothing found either way on automated access | All schemes; one Excel layout per house (40 or more); monthly | A site or layout changes and that house's funds go unknown |
| AMFI's site | [Terms](https://www.amfiindia.com/terms-of-use): limited personal, non-commercial access; other use needs written agreement | Links only | Same as above |
| [mfdata.in](https://mfdata.in/) | No terms found. Unknown operator | Says free, no key, holdings by fund family and month | May stop or be wrong without notice; it also learns which funds you look up |
| mfforecast.com, Punji, API Ninjas | Need a key or an account | Holdings by scheme | Ruled out: the app ships no keys and asks for no account |
| [fund-disclosures](https://github.com/subscriptionmanager26-png/fund-disclosures) (a person's project, hosted copy) | Code says MIT; nothing covers the data | Parsed from fund-house files, fortnightly and monthly, JSON | A personal server; a third party republishing the data |
| Overlap figures the fund houses publish themselves ([SEBI circular of 26 February 2026](https://www.sebi.gov.in/sebi_data/attachdocs/feb-2026/1772079826878.pdf)) | An official disclosure; each house's terms apply to its site | Category-wise overlap on each house's website, monthly; as far as seen, only between schemes of the same house | Does not answer overlap between two houses, so it cannot replace holdings |
| **You download the files and open them in the app** | Ordinary use of a public disclosure by you; nothing automated or republished | The funds you hold; parsing per layout; as fresh as your download | Work for you; an unknown layout is reported, never guessed |
| Do not build it | None | None | No overlap figures |

The same circular defines overlap by ISIN as the sum of the smaller weight of each shared security, which is
the rule of task 6.g. It was read through search results only.

**Recommendation:** you download the files and open them in the app, or leave the feature out. Both avoid
automating sites whose terms have not been read and telling a third party what you hold. If you prefer
automatic download, read the terms of the fund houses you care about first.

**Decision (27 December 2026, passed on by the coordinating session):** the app downloads the fund houses'
monthly portfolio files itself; you do not want to open them by hand, and the feature is not left out. Step 2
starts after phase 7, and no downloader is built and no fund-house site contacted until the terms are
confirmed. A fund house whose terms bar automated download is left out and its funds show as unknown.

#### Phase 6, step 2: overlap from PPFAS and Tata files (story ids 6.1 to 6.3)

- **6.1** How much two funds hold in common: each pair of equity funds in the portfolio shows its overlap
  percentage, its largest shared stocks and the date of the holdings.
- **6.2** My largest stocks across all funds: shares held directly and through funds are added together.
- **6.3** I am told when holdings are missing or old: such a fund is named as unknown, never 0% overlap.

- [x] 6.e Download and store holdings, with dates, pacing and failure handling
- [x] 6.f Match the same company across sources by its ISIN
- [x] 6.g Overlap is the sum of the smaller weight of each shared stock
- [x] 6.h Overlap table and largest-stocks list in the results and the copied or saved report
- [x] 6.i Tests: identical (100%), nothing shared (0%), hand-worked partial, missing and old data
- [x] 6.j Overlap shown in the installed app (passed Windows CI on PR #15)

**Who may be contacted.** Terms read on 27 December 2026 on the sites by the coordinating session; this
session could not reach them and did not read them itself.

| House | Terms | Files |
|---|---|---|
| PPFAS ([terms](https://amc.ppfas.com/other-links/disclaimer.php)) | Permit downloading for personal, non-commercial use | [One `.xlsx` per scheme and month](https://amc.ppfas.com/downloads/portfolio-disclosure/); share of net assets as a fraction |
| Tata ([terms](https://www.tatamutualfund.com/terms-use)) | Permit downloading for personal, non-commercial use | [One `.xlsx` for all schemes](https://www.tatamutualfund.com/schemes-related/portfolio); per cent |

Not contacted, their funds show as unknown: Aditya Birla (bars robots and downloading), Mirae and DSP
(restrict copying), HDFC and Kotak (refuse automated visits), SBI (terms silent; robots.txt disallows the
files), UTI and Nippon (terms silent), ICICI and Axis (terms not found) and every house not checked. AMFI's
site is not asked for holdings. Whether other houses' files may be opened by hand in the app is **your
decision**; the reader works on a file's bytes, and no screen to open one is built.

How it asks: only when a portfolio holds an equity fund of one of the two; as `AIFRS`, with no cookies;
redirects stay on the same site; a file is fetched once; a scheme missing from a newer month keeps its earlier
holdings and date until they are 75 days older than the newest (PPFAS's files are waited for only while a
scheme's last one is from the month before; Tata's one workbook is its whole month); a page is looked at only while the last month-end's files are missing, at most every 3 days, and not for 30 days after a refusal. The requests tell a fund house
that someone uses the app, not what they hold.

A fund is matched to a scheme by its name only, exactly, without plan and option; a renamed scheme shows as
unknown. Only company shares count (Indian and foreign ISINs; not bonds, fund units, REITs or InvITs; a foreign
row with a yield, or named as a fund, ETF or bond, is not counted). A
scheme whose shares come to under 20% is treated as not read. Old means a month-end over 75 days ago. Not
done: overlap for an imported statement portfolio.

**6.c, real files** (run by the coordinating session on the November 2026 files with
`cargo run --example read_holdings -- <ppfas|tata> <file.xlsx>`, at af1a153):

- **PPFAS**: Flexi Cap's ten largest match the published factsheet in name and percentage, 10 of 10. The ELSS
  and Large Cap files read 97.53% and 99.96% and were not compared with a factsheet.
- **Tata**: 66 schemes, all dated 30 November; 63 add up to the sum of the file's rows and three differ only
  by hedging rows that are left out. The ten largest of Flexi Cap, Small Cap, Large Cap, Value, Digital India,
  ELSS and Mid Cap match the November factsheet, 70 of 70 (one company is abbreviated there, and one tie for
  tenth place is broken the other way).

The first Tata run had found two faults, since fixed. Not covered: the app itself has not visited either site;
its link finders were run on saved copies of both pages.

**Automated visits** (read the same day): neither house's terms mention robots, scraping or automated access;
both permit downloading for non-commercial or personal use only and forbid distributing or modifying.
Tata's robots.txt allows everything; PPFAS's disallows some folders and PDF files, none of which the app asks
for.

#### Phase 6, step 3: files you open yourself (story 6.4)

Your decision, passed on by the coordinating session: PPFAS and Tata stay as they are; for other houses the app
links to each house's page and reads the file you download.

- **6.4** As an investor, I can open a holdings file I downloaded, and its funds count in the overlap. Accepted
  when the file's funds show with their holdings date, and a file the app can't read leaves its funds unknown
  and says why.
- **6.5** As an investor, I can reach each fund house's site from the app. Accepted when a fund with unknown
  holdings shows its fund house and a link that opens in my own browser. A page that isn't confirmed is
  replaced by the fund house's home page, and the app says so.

- [x] 6.k Let you pick a holdings file, read only on your computer
- [x] 6.l Show the funds and date found before using them, and refuse a file rather than guess
- [x] 6.m Use them in the overlap, the largest-stocks list and the report, and keep them until you replace or
  remove them
- [x] 6.n Test different layouts, damaged files, old months and unmatched fund names, using invented files only
- [x] 6.o Open a file, restart and remove it in the installed app
- [x] 6.p Add the fund house links, each confirmed from the fund house's own site or documents

**Reading.** The file is read in a second process with a time limit and, on Windows, a memory limit. It is
refused, with the reason, for: no date or a future date, no total of 100 to tell per cent from fractions,
shares adding to more than the whole, a sheet that names only the house, two tables for one fund, old `.xls`,
anything that is not a workbook. Nothing is kept until you have seen the funds and dates found and press
"Use these holdings". An older file never replaces a newer one, nor a newer download. Removing an opened file
works out the overlap of every saved analysis that used one again. A scheme is matched by its whole name, less
only plan and option words. Layouts are recognised by their ISIN, name and "% to NAV" style headings; files of
other houses have not been tried (none is downloaded or committed here), so some will be refused. **Holdings
of exchange-traded funds cannot be added yet** (they are known here by their NSE symbol, which no file
prints); the app says so and offers no link for them. A file opened from an analysis works out that
analysis's overlap again; other saved analyses keep theirs until a file is opened from them.

**Checked on real files.** The coordinating session opened the November 2026 Tata and PPFAS workbooks by hand:
dates, security counts and totals equal the automatic reading. Four Tata schemes are not read: the gold and
silver ETFs, which hold no shares, and Tata Ultra Short Term and Tata Floating Interest Rates, whose rows add
to more than the fund because they also list interest rate swaps; the app says so.

**Links.** Opened only when you click, in your own browser; the app never requests, checks or preloads them.
They are https, from a list in `backend/src/holdings/houses.rs`, and the whole address is shown. Addresses as
of 27 December 2026; this session visited none of them.

| House | Address | Where it came from |
|---|---|---|
| 360 ONE | <https://360.one/> | The house's home page: its domain was seen answering |
| Abakkus | <https://www.abakkusmf.com/statutory-disclosures.html> | The house's own page came up with fitting content |
| Aditya Birla Sun Life | <https://mutualfund.adityabirlacapital.com/forms-and-downloads/portfolio> | Portfolio page, opened by the coordinating session |
| Axis | <https://www.axismf.com/statutory-disclosures> | Portfolio page, opened by the coordinating session |
| Bandhan | <https://bandhanmutual.com/> | The house's home page: its domain was seen answering |
| Bank of India | <https://www.boimf.in/investor-corner#t2> | Address printed in the house's own document |
| Baroda BNP Paribas | <https://www.barodabnpparibasmf.in/downloads/monthly-portfolio-scheme> | The house's own page came up with fitting content |
| Canara Robeco | <https://canararobeco.com/> | The house's home page: its domain was seen answering |
| Capitalmind | <https://capitalmindmf.com/statutory-disclosures.html> | The house's own page came up with fitting content |
| Carnelian | <https://carnelianmf.com/statutory-disclosures> | The house's own page came up with fitting content |
| DSP | <https://www.dspim.com/mandatory-disclosures/portfolio-disclosures> | Portfolio page, opened by the coordinating session |
| Edelweiss | <https://edelweissmf.com/> | The house's home page: its domain was seen answering |
| Groww | <https://www.growwmf.in/statutory-disclosure/portfolio> | The house's own page came up with fitting content |
| HDFC | <https://www.hdfcfund.com/statutory-disclosure/portfolio/monthly-portfolio> | Address printed in the house's own document |
| Helios | <https://heliosmf.in/> | The house's home page: its domain was seen answering |
| HSBC | <https://www.assetmanagement.hsbc.co.in/> | Home page with a note: the listing seen ended in 2021 |
| ICICI Prudential | <https://www.icicipruamc.com/> | Home page with a note: its portfolio page gave 404 to a visit |
| Invesco | <https://invescomutualfund.com/> | The house's home page: its domain was seen answering |
| ITI | <https://www.itiamc.com/statuory-disclosure> | Address printed in the house's own document |
| Jio BlackRock | <https://jioblackrockamc.com/> | The house's home page: its domain was seen answering |
| JM Financial | <https://www.jmfinancialmf.com/downloads/Portfolio-Disclosure> | Address printed in the house's own document |
| Kotak Mahindra | <https://kotakmf.com/> | The house's home page: its domain was seen answering |
| LIC | <https://www.licmf.com/sid-disclosure> | Address printed in the house's own document |
| Mahindra Manulife | <https://mahindramanulife.com/> | The house's home page: its domain was seen answering |
| Mirae Asset | <https://www.miraeassetmf.co.in/> | Home page: its terms bar other links without approval |
| Motilal Oswal | <https://www.motilaloswalmf.com/downloads/scheme-portfolio-details> | Address printed in the house's own document |
| Navi | <https://navi.com/mutual-fund/downloads/portfolio> | The house's own page came up with fitting content |
| Nippon India | <https://mf.nipponindiaim.com/investor-service/downloads/factsheet-portfolio-and-other-disclosures> | Portfolio page, opened by the coordinating session |
| Old Bridge | <https://oldbridgemf.com/statutory-disclosures.html> | The house's own page came up with fitting content |
| PPFAS | <https://amc.ppfas.com/downloads/portfolio-disclosure/> | The page the app already reads (step 2) |
| quant | <https://quantmutual.com/statutory-disclosures> | Address printed in the house's own document |
| Quantum | <https://www.quantumamc.com/portfolio/combined/-1/1/0/0> | Address printed in the house's own document |
| Samco | <https://samcomf.com/> | The house's home page: its domain was seen answering |
| SBI | <https://www.sbimf.com/portfolios> | Portfolio page, opened by the coordinating session |
| Sundaram | <https://www.sundarammutual.com/> | Home page with a note: the address seen comes from an old merger document |
| Tata | <https://www.tatamutualfund.com/schemes-related/portfolio> | The page the app already reads (step 2) |
| Taurus | <https://taurusmutualfund.com/> | The house's home page: its domain was seen answering |
| Unifi | <https://unifimf.com/statutorydocuments/> | The house's own page came up with fitting content |
| Union | <https://www.unionmf.com/about-us/downloads/monthly-portfolio> | Address printed in the house's own document |
| UTI | <https://www.utimf.com/downloads/consolidate-all-portfolio-disclosure> | Portfolio page, opened by the coordinating session |
| Zerodha | <https://www.zerodhafundhouse.com/resources/disclosures> | The house's disclosures page; no monthly holdings were seen on it, and the app says to look for the monthly portfolio |

No page or site of these could be confirmed, so they link to AMFI's home page with "look for Portfolio
Disclosure" (the only AMFI link its [linking policy](https://www.amfiindia.com/terms-of-use) allows): AlphaGrep, Angel One, ASK, Bajaj Finserv, Choice, Franklin Templeton, IL&FS, Lakshya, Monarch, NJ, PGIM India, Shriram, The Wealth Company, Trust, WhiteOak Capital. So
does a fund of a house not listed. The 56 houses and a scheme of each come from AMFI's NAV file of 24 December
2026; all addresses and names were gathered by the coordinating session.

### Phase 7: import your own portfolio from a CAS statement

- [x] 7.a Layouts studied
- [x] 7.b Password-protected PDFs opened safely
- [x] 7.c CAMS and KFintech statements read
- [x] 7.d NSDL and CDSL statements read
- [x] 7.e Funds in both kinds of statement held once; matched by ISIN to price history
- [x] 7.f Splits, bonus, merged funds and closed holdings handled or flagged
- [x] 7.g Stored without private details, encrypted by Windows, with a delete button
- [x] 7.h Gain and yearly return from dated purchases
- [x] 7.i Backtest and goal simulation on the real holdings
- [x] 7.j Import, review, portfolio and goal screens; asks before anything goes to an AI provider
- [x] 7.k Tests with invented statements
- [x] 7.l AI request built from a fixed list of fields, shown before you agree; privacy tests
- [x] 7.m An invented statement reaches the goal result in the installed app

Stories 7.1 to 7.7 are covered by these tasks.

**Reading.** The layouts follow published descriptions and [casparser](https://github.com/codereverser/casparser)
(MIT), read on 27 December 2026; no code was copied and **no real statement has been tried**. PDFs are opened
with `lopdf` (MIT), passwords included, and `cas/pdf/glyphs.rs` works out where each piece of text stands.
(`pdf-extract` was tried first and dropped: it pins an older `lopdf` that needs the unmaintained `ttf-parser`,
which `cargo audit` flags.) The running app reads each file in a second
process with a 90-second limit and, on Windows, a 1 GiB memory limit; files over 25 MiB, 500 pages or 3
million characters are refused. Rows of demat statements are read by arithmetic (quantity x price = value),
and rows that do not add up, or that add up in two different ways, are listed for you instead of guessed.
Company bonds, debentures and preference shares (by the security type in the ISIN) and government securities
are counted as debt, REIT and InvIT units with equity, sovereign gold bonds as gold. Where no cost is printed,
cost is that of the units left, first in, first out.

**Limits.** A summary or demat statement has no purchase history, so it gives no yearly return of your own.
Splits and mergers are not reconstructed: a holding whose transactions do not add up to its units is flagged.
Bonds and other holdings without a free price history keep the statement's value and are left out of the
backtest, named with their share. Tax in the holdings' goal result includes gains already made where the cost
is known (the others are named), but treats every holding as held from today for the long-term and exit-load
rules, and taxes a bond like a debt fund. A registrar statement does not count units held in demat form: when
the two kinds of statement differ, the holding says so.

**Privacy.** A holding's stored name comes from AMFI's or NSE's list, or is typed by you, or is built from
fixed words and the ISIN. Statement text beside a row is shown only on the review screen and never stored,
because it can hold a person's name. To fetch listed names, reading a statement asks AMFI and NSE for their
lists. The PDF, its password and lines not understood are never stored or logged. The portfolio is sealed with
Windows DPAPI (held in memory only if that fails). The AI request is built from a fixed structure: the fund's
name in AMFI's list or the share's exchange symbol, percentages and results. Pricing sends AMFI, NSE, Yahoo
and mfapi requests about the funds and shares held, as an analysis does.

### How monthly investing is computed

Instalments are made at the start of each month and rise once a year by the step-up. The simulation adds
them along the same resampled months as the one-time amount. "Money put in" is the capital plus every
instalment; a loss is ending below it. With a target amount, each simulated future has one smallest first-year
monthly amount that reaches it; the figures shown are the 50th and 80th percentiles of those. The
backtest of the past still assumes a one-time investment, and the report says so. No check-in, alert or
advice to invest any amount is given.


### Phase 8: current interest and inflation rates

Rates are never used to predict share prices.

- 8.1 I can see today's interest and inflation rates: the repo rate, a government bond yield and the latest
  official inflation, with their dates and source, saying when one is old or could not be updated.
- 8.2 Past years are judged by the rates of their time: risk measures in the backtest and out-of-sample test use
  each period's safe return, and past returns are shown before and after actual inflation.
- 8.3 My goal is worked out from current rates: expected debt returns follow current bond yields, inflation
  starts from the latest official rate, and I can see and change both.
- 8.4 I can see my chance with interest rates 1 and 2 points higher and lower, and the same for inflation, with
  the effect on debt funds explained.
- 8.5 The last saved rates are used offline, and a saved analysis keeps the rates it was made with.

- [x] 8.a Sources for the repo rate, treasury bill and bond yields and inflation, past years included; terms recorded
- [x] 8.b Fetch and save rates with date and source, refuse impossible values, never hold up an analysis
  (inflation is fetched; the repo rate and yields are a dated table with typed values)
- [x] 8.c Each period's safe return in the risk measures, benchmark and scoring
- [x] 8.d Expected debt returns from current yields, moving to the long-run assumption for long goals
- [x] 8.e Inflation starts from the latest official rate and eases to the target; a goal's own rate stays separate
- [x] 8.f Rate and inflation scenarios (debt funds' rate sensitivity is assumed by type, not measured)
- [x] 8.g Rates shown in the app, reports, copy and save; the AI is given only dated figures
- [x] 8.h Tests: worked examples, missing months, old or wrong data, no connection, fixed rates match Python
- [x] 8.i An analysis with current rates, then offline, in the installed app

**Sources and terms**, read on the sites on 27 December 2026 by the coordinating session; this session could
not reach them.

- **Reserve Bank of India** (repo rate, 91-day bill and 10-year yields, inflation target, past years): its
  copyright policy allows accurate reproduction with the source named. It forbids linking to inner pages, and its
  robots.txt refuses automated requests, so the app shows no RBI link and **fetches nothing from it**. The figures
  ship as a dated table in `backend/src/rates.rs`; the person can type newer ones.
- **Ministry of Statistics** (inflation): the portal's terms allow reuse of open data, consumer prices included,
  with the source named, free and without registration. The app asks
  `api.mospi.gov.in/api/cpi/getCPIData` (no token, User-Agent "AIFRS") at most every 3 days and only when a newer
  month should be out; a refusal stops it for 30 days. The address is undocumented, so any other shape of reply
  counts as a failure and the last figure stands, with its date.
- **Past years** are April to March. Treasury bill yields are our own averages of the RBI Handbook's monthly
  market figures, not auction cut-offs. 2025-26 inflation (2.1%) is our own month-weighted figure across a change
  of base year. April to June 2026 gives the yield since then.

In a rate scenario the price of money held once moves at the start, and the yield earned afterwards moves too,
added on top of the long-run limit in later years. The repo rate and Treasury bill yield typed by a person are
shown, not used in the calculations.

**Assumptions, not measurements:** debt's assumed yearly return moves from today's 10-year yield to 6.5% over ten
years; inflation eases from the latest figure to 4% in equal steps over three years; a debt fund's price sensitivity to rates is
taken from the kind of fund in its name, as the app has no history of yields to measure each fund's own.

### Phase 9: fund selection

The user decided: "Use all three rules". Built after the Windows 11 look was merged. Every
number below is a judgement call by the builder, not advice or a finding from data, and the app's notes
will say so. `backend/` and `UI/` (the web app) do not change.

**Stories**

- 9.1 As someone who chose a risk level, I see it change how much is in equity and in which company
  sizes, not only which funds pass.
- 9.2 As someone with debt in the mix, its funds are chosen for safety and it does not rest on one fund.
- 9.3 As someone who needs the money soon, I am not put in shares, or in a sector or theme.
- 9.4 As someone who ticked gold, gold is judged by gold's own swings.

A range of risk levels counts as its upper end, and the results say so.

**Equity ceiling by risk** (the goal can only tighten it; the excess goes to debt)

| Ultra Conservative | Conservative | Moderate | Aggressive | Very Aggressive, Speculative |
|---|---|---|---|---|
| 20% | 40% | 75% | 85% | 90% |

Reason: each step is large enough to see, and Moderate keeps the 75% a long retirement goal has now.
Effect: a wealth goal over 10 years at Moderate falls from 85% to 75% equity.

**Equity split by company size** (large / mid / small, as SEBI's categories define them)

| Horizon | Conservative or lower | Moderate | Aggressive or higher |
|---|---|---|---|
| under 5 years | 100 / 0 / 0 | 85 / 15 / 0 | 75 / 20 / 5 |
| 5 to 10 years | 85 / 15 / 0 | 70 / 20 / 10 | 55 / 25 / 20 |
| over 10 years | 80 / 20 / 0 | 60 / 25 / 15 | 50 / 25 / 25 |

Reason: smaller companies fall further and take longer to recover, so they need time and willingness.
So retirement in 25 years at Moderate (60/25/15) differs from wealth over 10 years at Moderate
(70/20/10), because of the horizon.

How a holding counts: a share by its NSE index (Nifty 100 large, Midcap 150 mid, Smallcap 250 small);
a size fund or size index fund by its size; "large and mid cap" half and half; flexi-cap,
focused, value, contra, dividend yield, tax saver and whole-market index funds as 70/20/10 (an
assumption: their holdings are not read for this); a sector or theme fund stays a satellite and counts
as 70/20/10 too. A multi-cap fund or index is 50/25/25: it has to keep at least 25% each in large, mid and
small companies (AMFI's investor booklet, as reported by a web search; neither AMFI's nor SEBI's text could
be opened from the build session). It was counted 70/20/10 until a comparison run had been seen; the
correction is of a fact. For flexi-cap and the like, 70/20/10 is also the split aimed at for Moderate over
5 to 10 years, so any four such funds look like an exact fit there whatever they own. Their real split may
be quite different. An index fund or ETF is taken as large only if it is known to follow the Nifty 50,
Next 50, Nifty 100 or Sensex; one that says mid, small or micro is that size; any other (factor,
sector or foreign index) is held as if small, under the category limit. A size with no eligible holding gives its share to the next larger size, and a note says so.

How the holdings are picked: among sets of up to four equity holdings, the best-ranked one that keeps every
limit and comes within about a point of the split is taken; where none does, the one that keeps the limits
and comes nearest, with excess going up in size. Two funds on one large-company index (the Nifty 50,
Nifty 100 and Sensex count as one; the Next 50 as another) are not both held unless the limits need it.

**One fund category**

- No more than 20% of the portfolio in any one equity fund category (mid cap, small cap, focused,
  flexi cap and so on). Reason: a fifth, so one style of management is never a quarter or more, as
  focused funds were in the live test. Large-cap index funds and ETFs are outside it: they hold the
  large market itself and carry no manager's style. The 25% limit on one holding still applies to them.
- Where this and the size split disagree (mid cap at Aggressive can ask for 21%), the category limit
  wins and the excess goes to the next larger size. If no large-cap index fund or other category is
  eligible to take it, the largest-company holding takes it and a warning says so.

**Debt**

- Debt funds are always scored on the defensive weights, whatever the goal's growth tilt.
- A fund that swings less than 1% a year has no Sharpe, Sortino or Calmar ratio (the floor shown on
  screen since the correctness fixes), so those are left out of its score instead of deciding it, and
  its swings count as 1% when holdings are weighted. Liquid funds then neither win on a ratio of
  almost nothing nor take the whole debt share.
- Credit risk funds: left out below Aggressive; where allowed, at most one, at most 10% of the
  portfolio, and never the only debt fund.
- When debt is more than 10% of the portfolio: at least two debt funds from different categories, at
  most one from each, none above 60% of the debt share or 25% of the portfolio. So 15% debt
  (retirement over 25 years) is at least two funds. Reason: it no longer rests on one manager.
- Too few eligible debt funds to hold to this: the calmest fund that is not credit risk takes more,
  and a warning names it. No other rule bends.

**Time**

- Horizon of 1 year or less: no shares and no equity funds, whatever the goal; that share goes to debt.
- Horizon under 5 years: no sector or theme funds. Exactly 5 years allows them.
- The results say either in one line.

**Gold**: only when ticked, never above the goal mix's gold share, with one exception: where no debt can be
held and equity would otherwise pass the risk level's limit. Equity stays at the limit either way. Found
after 0.2.0 was released (a 12-year wealth goal at Moderate with no debt fund gave 90% equity against 75%).

**The user's rule for that case** (29 Dec 2026, as relayed by the orchestrator: "yes, cap gold and leave the
rest un invested only if it improves the chances of reaching the target"):
- Two mixes are compared on the same simulated futures: gold takes the excess, or gold keeps its share and
  the rest is **not invested**, earning 0%. The chance compared is the one the report leads with (after tax
  and costs where worked out). The cash mix is used only when its chance is strictly higher; a tie, or no
  target or amount to work a chance out from, keeps gold. Which funds are picked is never affected.
- The report says which was used and both chances, suggests ticking Mutual Funds/ETFs when that is why there
  is no debt, and says so plainly when gold is left as the largest part: a lot in one asset, not a cautious
  mix.
- Money not invested is a line of the portfolio ("cash"), so it is in the table, amounts, backtest,
  benchmark, out-of-sample test, simulation, tax and costs, What if, saved plans and reports.
- My choices where the rule did not say: the out-of-sample test applies whichever mix the live portfolio
  uses to each past year the case arose in, without choosing again year by year; What if keeps the
  portfolio's split and moves equity to and from the cash part, saying a full analysis may choose otherwise.
- Why it rarely picks cash: the simulation caps the average return at the mix's long-run assumption (gold 8%,
  cash 0%), so where the tested history beat those, cash only lowers the average. It wins mostly where the
  target is easily in reach, or gold or the whole mix did poorly over the tested years.

**How often it is used**, on live prices on 29 Dec 2026: wealth goal, only Stocks and Gold ticked (so no
debt), 1,00,000 invested, targets of 4%, 8% and 12% a year, before tax. Chances are cash mix against gold mix.

| Risk level | 3 years | 5 years | 15 years |
|---|---|---|---|
| Ultra Conservative | nothing passed | 100% gold, outside the rule | 100% gold, outside the rule |
| Conservative | nothing passed | 100% gold, outside the rule | 100% gold, outside the rule |
| Moderate | nothing passed | cash once: 4% (88 v 87); gold at 8% (59.9 v 65.9), 12% (26.1 v 38.8) | gold: 94.8 v 96.1, 63.1 v 72.7, 18 v 32 |
| Aggressive | nothing passed | gold: 96.3 v 96.5, 74.4 v 76.7, 28.9 v 34 | gold: 89.7 v 91.2, 65.7 v 69.1, 35.2 v 38.1 |
| Very Aggressive, Speculative | nothing passed | case does not arise (90/10) | case does not arise (90/10) |

So cash was used in 1 of the 12 runs where the case arose. Where no equity passes the screen (the two lowest
levels here) gold is all there is, so equity is not at its limit and the rule does not apply: the portfolio
is **100% gold**, as before.

**The user's decision on that case** (30 Dec 2026, as relayed by the orchestrator: "The app should suggest
100% gold, but with an explicit warning that gold prices can fall a lot, and the safer choice would be debt
mutual funds or liquid mutual funds."):
- The mix stays 100% gold. Wherever gold is the whole portfolio, at any risk level, one warning says so: one
  asset; prices can fall a lot, with the worst fall of the gold held over its tested history where there is
  one; debt or liquid mutual funds would be the safer choice, though they can lose money too.
- The user added "or a mix of debt plus gold" (30 Dec 2026, as relayed): the safer choices named are debt or
  liquid mutual funds, or a mix of debt funds and gold. Wording only; the mix stays all gold.
- It then says one of: tick Mutual Funds/ETFs; none passed this goal's limits; or some passed but the mix
  and limits left none in (my addition, so that "none passed" is never said falsely).
- It is one of the goal's warnings, so reports, saved analyses and the AI prompt carry it. The app shows it
  under the Suggested portfolio heading (not again under Goal fit), and a copied or saved report has it at
  the head. Analyses saved before this show it when opened; their stored report text is unchanged.
- The note that gold swung more than usual is made part of this warning, so there is only one about gold.

Its price swings are judged over its
whole history (the history the goal already asks for) against a limit of 25% a year, not on the larger of
the past year and the history, and not against the risk level's per-holding limit (in the live test at
Moderate every gold fund failed that 20% limit). **Silver is not gold**: silver funds and ETFs are left
out.

Measured by another session from AMFI's NAVs, Nippon India funds, 26 December 2016 to 24 December 2026
(daily returns, annualised; the one unit-change jump left out); not re-run here:

| | past year | whole history | worst fall |
|---|---|---|---|
| Gold ETF (Gold BeES) | 27.9% | 14.9% | |
| Gold savings fund | 29.6% | 15.8% | 32% |
| Silver ETF, from February 2022 | 54.8% | 32.7% | 62% |

So 25% on the past year would still shut out all gold today. On the whole history ordinary gold passes
and silver would not, and the limit is not raised to fit one unusual year. Because gold is jumpy now,
the results say so in one line, for example "Gold swung about 28% over the past year against 15% over
ten years".

The goal's limit on the worst fall still applies. A 32% fall is beyond it for money needed soon (for
example a home within 7 years, limits 12% to 30%), so gold drops out there: the report names the limit
and says where gold's share went. Retirement over 25 years allows 55%, so gold passes. Both are tested,
with 28% past year and 15% over the history as a fixture.

**Unchanged**: at most 25% in one holding and four holdings per class, at most two
satellites of 10% each, and a higher target return never brings in riskier holdings (a test will hold
this). The same rules run in the out-of-sample and walk-forward tests, what-if and plans. The portfolio
page keeps showing the goal's own mix, since its form asks no risk level. The what-if note about a risk step changing nothing will be rewritten, since a step now
changes the mix. Saved analyses keep their own figures.

**Tasks**: size and category of each fund from AMFI's category names; the two tables in `goals.rs`;
debt and gold rules in `scoring.rs` and `portfolio.rs`; notes; the other paths above; tests at exactly
1 and 5 years and at Aggressive, each risk step, a missing size, debt safety, and the user's case
(retirement, 25 years, Moderate, ₹10,00,000 and ₹30,000 a month: holds gold, no credit risk fund, and
more than one debt fund where available); parity checks kept where the rules still match Python, the
differences listed under "Deliberate differences".

**Separate small change, after the look is merged** (done, 28 December): name the two Budget memoranda as the tax rules'
sources (`https://www.indiabudget.gov.in/doc/memo.pdf` and
`https://www.indiabudget.gov.in/budget2024-25/doc/memo.pdf`), saying they are memoranda to the Bills,
not the Acts as passed; transaction tax rates and stamp duty keep their present sources. Another
session read them; this one cannot open that site. No rate changes.

**Old against new**: before merging, run both rule sets through the out-of-sample test on the same
prices for five cases (retirement 25 years Moderate and Aggressive, wealth 10 and 1 years Moderate,
home 5 years Conservative), and report each year's return, the chained return, the worst fall and the
swing, including where the new rules do worse. The numbers above are fixed before this is run and are
not adjusted to it. It needs real price history; if that cannot be fetched here, the pull request says
it was not run.

**Old rules against new, run on 28 December 2026** (`cargo run --release --example compare_rules`:
the out-of-sample test on live prices, the five cases fixed beforehand, no limit or table adjusted to the
results). The first run is the first version of the new rules. The final run is what ships, after review
changed how holdings are picked. Return is per year, chained; fall is the worst fall; swing is volatility.
All in %.

| Case | Rules | Each year | Return | Worst fall | Swing | Benchmark return |
|---|---|---|---|---|---|---|
| Retirement 25y, Moderate | old | 28.6, 27.0, 6.5, 2.7 | 15.6 | -12.6 | 9.8 | 11.5 |
| | first run | 28.5, 27.2, 8.6, 4.2 | 16.6 | -10.8 | 9.7 | 11.4 |
| | final | 21.0, 19.0, 13.5, 3.3 | 14.0 | -12.6 | 9.9 | 11.4 |
| Retirement 25y, Aggressive | old | 19.5, 23.1, 6.5, 2.7 | 12.7 | -13.2 | 10.2 | 11.5 |
| | first run | 20.3, 16.0, 8.6, 7.0 | 12.8 | -13.8 | 9.8 | 11.4 |
| | final | 24.2, 20.6, 12.7, 7.7 | 16.1 | -10.8 | 10.0 | 11.4 |
| Wealth 10y, Moderate | old | 28.6, 27.0, 6.5, 2.7 | 15.6 | -12.6 | 9.8 | 11.5 |
| | first run | 28.5, 27.2, 8.6, 4.2 | 16.6 | -10.8 | 9.7 | 11.4 |
| | final | 27.5, 18.4, 14.0, 3.4 | 15.5 | -10.2 | 9.1 | 11.5 |
| Wealth 1y, Moderate | old | 9.2, 4.8, 18.1, 15.2, 14.9, 5.6 | 11.2 | -6.2 | 5.7 | 10.9 |
| | final | 3.4, 5.6, 7.8, 8.6, 13.9, 4.3 | 7.2 | -2.3 | 1.9 | 9.0 |
| Home 5y, Conservative | old | 3.9, 4.9, 7.6, 7.6, 7.2, 6.2 | 6.2 | -4.2 | 1.8 | 7.5 |
| | final | 3.8, 4.9, 7.0, 7.4, 6.8, 5.7 | 5.9 | -5.5 | 2.4 | 7.3 |

Where the new rules do worse than the old:

- **Retirement, Moderate:** 1.6 points less return a year, the same fall and a little more swing. The first
  run had this case ahead of the old rules; it no longer is.
- **Wealth 10 years, Moderate:** 0.1 point less return, with a smaller fall and less swing: about the same.
- **One year:** much less return (it holds no shares, as decided), and it trailed its own benchmark in all
  six years. The fall and swing were far smaller.
- **Home in 5 years, Conservative:** worse on every measure: less return, a deeper fall and more swing.

Retirement, Aggressive does better than the old rules on return and fall, with much the same swing.

**None of this is a fresh test.** The way holdings are picked was changed three times after results had been
seen, each time to make the written rule work, and one fact (multi-cap funds) was corrected after that. The
limits and the split table did not change. Every version that was run, as return / worst fall / swing:

| Version of the new rules | Retirement Moderate | Retirement Aggressive | Wealth 10y Moderate |
|---|---|---|---|
| 1. As first written | 16.6 / -10.8 / 9.7 | 12.8 / -13.8 / 9.8 | as Retirement |
| 2. Near-copies, shortlist and index sizes fixed | 16.3 / -10.8 / 9.5 | 12.5 / -13.8 / 9.6 | as Retirement |
| 3. Room made for holdings that may hold more | 14.3 / -14.0 / 9.8 | 13.2 / -15.5 / 9.9 | 13.6 / -10.9 / 9.6 |
| 4. The stated size split enforced | 15.2 / -10.4 / 9.7 | 15.0 / -13.5 / 10.1 | 13.6 / -10.9 / 9.6 |
| 5. Holdings picked as a whole set | 14.0 / -12.6 / 9.9 | 15.9 / -10.8 / 10.1 | 14.7 / -11.8 / 9.2 |
| 6. Final: multi-cap counted 50/25/25 | 14.0 / -12.6 / 9.9 | 16.1 / -10.8 / 10.0 | 15.5 / -10.2 / 9.1 |

One year and Home in 5 years came out the same in every version. Over the same four years the Moderate
long cases moved by 2 to 3 points a year between versions, which is more than the gap to the old rules.

Four to six years of one market, with only today's funds, is weak evidence either way.

**Why Retirement and Wealth, both Moderate, once matched.** In the first version, shares and capped funds
ranked first used up the limits, so the mid and small-company parts were not met and both cases fell to the
same holdings. In the final run they hold different funds in every year, and each meets its own split:
Retirement holds separate large, mid and small-company funds (45 / 18.75 / 11.25 of the portfolio); Wealth
meets 52.5 / 15 / 7.5 with flexi-cap and similar funds, which the rules count as 70 / 20 / 10 large, mid
and small. That count is an assumption about those funds, not their holdings. Two goals can still share
funds, or all of them, when the eligible funds leave no other set.

### Saved plan, after the first pictures with amounts

Decided overnight: a plan's check-ins stay before tax and costs and say so beside the figure. Tax turns on
when each purchase was made, and an entry records only what the investments are worth and what was put in,
so an after-tax check-in would rest on invented dates. The plan also carries the report's after-tax chance
at the start, labelled, so that the two screens are not taken to disagree. To undo: drop
`start_chance_after_tax`.

## Architecture

```
AIFRS.exe  (WinUI 3, C#)  --loopback HTTP + per-launch token-->  aifrs-backend.exe  (Rust)
   |  starts, watches and stops the backend                          |  SQLite (bundled)
   |  no web view, no browser                                        |  NSE, Yahoo, AMFI, mfapi
   |                                                                 |  Gemini / Claude / OpenAI / compatible
```

```
AIFRS_Windows/
  backend/            Rust crate: library + `aifrs-backend` binary
  app/
    AIFRS.Core/       plain .NET: API client, view models, formatting, chart geometry, backend process
    AIFRS.Core.Tests/ unit tests (run on Linux and Windows)
    AIFRS/            WinUI 3 window and pages (thin; builds only on Windows)
    AIFRS.UITests/    drives the installed app through UI Automation (Windows CI only)
  installer/          Inno Setup script (per-user install, no admin rights)
  parity/             runs the Python code on fixed inputs and writes golden fixtures
  scripts/            the gate
```

### Process lifecycle

- The app generates a random token per launch and passes it to the backend in the `AIFRS_TOKEN`
  environment variable (never on the command line, which other processes can read).
- The backend binds `127.0.0.1` on a free port and prints `AIFRS_READY port=N`.
- Every request needs `Authorization: Bearer <token>`.
- The backend exits when the app asks (`POST /shutdown`) or when its stdin closes, so it cannot
  outlive the app. The app also puts it in a kill-on-close job object.

### Storage

SQLite in `%LOCALAPPDATA%\AIFRS`: `mf_schemes`, `mf_nav_prices`, `analysis_sessions` (with the run's
state as JSON, replacing the LangGraph Postgres checkpointer), `ingestion_runs`, `settings`.

### API keys

Anthropic's docs were read directly; the other vendors' doc sites are blocked in the development
environment, so their formats follow the official SDK packages and are tested against fakes, not yet
against the live services.

One key per provider, encrypted with Windows DPAPI (current user) before it is written to the
database. Never written in plain text, never logged, never returned by the API (only `has_key`).
Changing a provider's base URL discards its stored key, so a key is only ever sent to the host it was
entered for. Non-Windows builds (tests) keep keys in memory only.

## API contract

All routes require the bearer token. Session routes also require `X-User-Id` (the app persists one
per installation), kept for parity: another id's session reads as 404.

| Route | Behaviour |
|---|---|
| `GET /health` | `{"status":"ok","version":"..."}` |
| `POST /shutdown` | 202, then the process exits |
| `POST /api/sessions` | Body and validation as the Python `CreateSessionRequest`, plus optional `monthly_sip` (to 1e9), `step_up_pct` (0 to 50), `inflation_pct` (0 to 20) and `target_in_todays_money`; 422 on bad input |
| `POST /api/sessions/{id}/run` | 202; 404, 409 (already started), 429 (2 running), 503 (4 running) |
| `POST /api/sessions/{id}/cancel` | 202, the run stops and reads as failed, "You stopped this analysis."; 404, 409 (not running) |
| `GET /api/sessions` | Newest first |
| `GET /api/sessions/{id}` | As the Python detail response, plus `overlap` when the portfolio has an equity fund |
| `GET /api/sessions/{id}/price-history` | Weekly, rebased to 100; 502 if the source fails |
| `GET`, `POST /api/plans` | Saved plans and whether reminders are on; save a finished analysis as one |
| `GET`, `DELETE /api/plans/{id}` | Standing, monthly range and entries |
| `POST /api/plans/{id}/entries`, `PUT`, `DELETE .../{entry}` | What the investments were worth |
| `PUT /api/plan-reminders` | Turn check-in reminders on or off |
| `POST /api/portfolio/read` | Read a statement file at a path with its password; stores nothing |
| `GET`, `POST`, `PUT`, `DELETE /api/portfolio` | The holdings; add a checked statement; replace with corrections; delete |
| `POST /api/portfolio/report`, `.../goal` | How the holdings stand; chosen holdings against a goal |
| `POST /api/portfolio/commentary/preview`, `.../commentary` | The exact AI request; send the one you were shown, once |
| `GET /api/sessions/{id}/stream` | Server-sent `status` events, max 5 open streams |
| `GET/PUT /api/rates` | Rates with date and source, suggested figures for `?years=`, and typed values |
| `GET /api/holdings` | Fund houses' pages and the files opened |
| `POST /api/holdings/file` | Say what a chosen holdings file holds; with `use`, keep it and recompute one analysis's overlap |
| `POST /api/holdings/remove` | Forget an opened scheme and recompute the analyses that used it |
| `GET /api/settings` | Provider, and per provider: model, base URL, `has_key` |
| `PUT /api/settings` | Choose provider, model, base URL; set or clear a key |
| `POST /api/settings/test` | One tiny request to the chosen model; returns ok or a readable reason |
| `GET /api/settings/models` | Model ids from the provider's own list endpoint |
| `GET /api/ingestion` | Fund-data state: last run, scheme count, whether a run is in progress |

## Report providers

| Provider | Endpoint | Default model |
|---|---|---|
| Gemini | `generativelanguage.googleapis.com/v1beta/models/{model}:generateContent` | `gemini-3.8-flash` |
| Claude | `api.anthropic.com/v1/messages` | `claude-opus-5-6` |
| OpenAI | `api.openai.com/v1/responses` | `gpt-6.3-astra` |
| Any other | `{base URL}/chat/completions` (OpenAI-compatible) | entered by the user |

Model ids come from the vendors' own SDK packages (`google-genai` 3.12.0, `anthropic` 2.25.0,
`openai` 3.76.1). The model field is free text and can be filled from the provider's model list, so a
retired default is a setting change, not a new build. As in the Python app, a failed or missing LLM
never fails a run: it finishes with the deterministic report and says why.

## Easy AI sign-in (scope added 26 Dec 2026)

Relayed from the originating session as approved by the user; built in M4, alongside the manual
provider/model/key panel.

1. **Connect with OpenRouter** is the main button: OAuth with PKCE (S256), the system browser and a
   loopback callback. The UI says plainly that usage is billed to the person's OpenRouter credit.
2. **Guided key setup** for Gemini, Claude and OpenAI: open the key page, paste once, the app tests
   the key and reports the result in plain language.
3. **Automatic (recommended)** model choice from a short list, limited to what the connected account
   offers, with manual override. No model is claimed best beyond what was tested; without real keys
   the ranking is marked untested.
4. **Sign in with ChatGPT** (not built yet, see "Needs the user"): first establish desktop/loopback support, open-source registration and
   model selection from OpenAI's documentation. Registration and terms are the user's to do. The
   button stays out of the released UI until it really works.
5. With no AI connected the app still gives its numbers and the basic report.

No sign-in with Claude or Google consumer subscriptions, and no reuse of their CLI tokens: their
terms do not allow it. Tokens are stored like API keys. OAuth and provider servers are faked
deterministically in tests.

## Licence and distribution

Apache License 2.0, copyright "FinAgents India contributors" (`LICENSE` and `NOTICE` at the repository
root). `setup.exe` installs both, the disclaimer, and `THIRD-PARTY-NOTICES.txt`, which
`scripts/notices.py` generates from what is actually shipped; the build fails on a licence that cannot be
redistributed. Microsoft's Windows App SDK and C++ runtime ship under Microsoft's redistributable terms.

Free for everyone: no key, account or server of anyone's is built in, no telemetry, ads, affiliate links
or paid features. AI usage is billed only to an account the person connects. A test scans the installed
files for credentials. CI uses standard GitHub-hosted runners with short artifact retention.

## Legal safety

The disclaimer is one file, `legal/DISCLAIMER.txt`, used by the installer, the app, the backend and the
README. It is added to every report by code, never by the model. A disclaimer does not make a regulated
activity unregulated (SEBI Investment Advisers Regulations 2013 and Research Analysts Regulations 2014),
so the app is also designed around it: no buy/sell/hold calls, price targets or promised returns; neutral
wording ("illustrative portfolio", "highest-scoring in this screen"; not "model portfolio", which
summaries of SEBI's 2024-25 research analyst changes list as a regulated research service); the model is instructed the same way. The
app never claims to be SEBI registered, approved, compliant or exempt. Whether offering it needs
registration is a question for a lawyer, not for this code.

### SEBI texts: what was and was not read

The user read the Investment Advisers Regulations (to Aug 2025) and the April 2020 Research Analysts
Regulations. The current Research Analysts text could not be opened from the development environment
(`sebi.gov.in` is blocked). Search summaries (26 Dec 2026), not the text itself, say that the 2024-25
amendments added model portfolios to research services, added "for consideration" to the research
analyst definition and require disclosure of AI use, and that a consolidated text amended to October 2026
exists. A lawyer should read the current text before the app is offered widely.

## Data sources and their terms

Each PC fetches for its own user; the project redistributes nothing. The terms below come from search
excerpts (26 Dec 2026), not full reading; the sites are blocked in the development environment.

| Source | What the terms reportedly say | Concern |
|---|---|---|
| Yahoo Finance | [Terms of Service](https://legal.yahoo.com/xw/en/yahoo/terms/otos/index.html) bar collecting data by automated means and restrict commercial use | **High**: the app fetches automatically, through endpoints Yahoo does not offer as a public API |
| NSE | [Terms of Use](https://www.nseindia.com/nse-terms-of-use) bar systematic or automated collection, including scraping | **High**: same |
| AMFI | Not found | Unknown |
| mfapi.in | Not found; its limit of 300 requests a minute is observed (the app paces at 270) | Unknown: a free third-party service with no stated guarantee |

The two fund houses whose portfolio files are downloaded for fund overlap are under phase 6 above.

Whether to publish an app that reads Yahoo and NSE this way is the user's decision (see below). The
Python app in this repository uses the same sources through `yfinance` and `nselib`.

## Testing and gate

- Rust: `cargo test`, `clippy -D warnings`, `fmt --check`, line coverage floor (cargo-llvm-cov).
- C#: xunit on `AIFRS.Core`, line coverage floor.
- Parity: fixtures written by the real Python code; Rust must match to 1e-9 relative on floats before
  rounding and exactly on rounded values, text and choices. The Monte Carlo reproduces NumPy's
  `default_rng` (SeedSequence + PCG64) bit for bit, checked by fixtures. One documented exception: a
  capped `assumed_return_pct` sits exactly on a rounding boundary, where CPUs' `log1p`/`expm1` differ in
  the last bit, so one unit in its second decimal is allowed. The CI `parity` job reruns the Python code.
- Windows CI: build, all tests, build `setup.exe`, silent install, launch `AIFRS.exe`, check the
  backend comes up, rejects a missing token, listens only on loopback and exits with the app; UI
  journeys against a test backend with fake outside services; upload `setup.exe`.
- A skipped or ignored test fails the gate.
- Live probes of NSE, Yahoo, mfapi and AMFI run in CI as their own job, because they depend on other
  people's servers (the Python gate keeps its `live` stage separate for the same reason). It must pass
  like any other; if a source was down, run it again.

## Memory and crash safety (added 26 Dec 2026)

| Risk | What guards it |
|---|---|
| Memory errors | `unsafe` is refused by the compiler settings everywhere except the DPAPI calls in `secrets.rs`; each block there does one thing and says why |
| Errors in that code or in SQLite's C | The `memory` stage runs every Rust test under AddressSanitizer: on Linux with SQLite instrumented and leaks reported, on Windows for the DPAPI calls |
| Panics on bad data | Property tests feed random and malformed input to every parser and to the whole screen-to-backtest path |
| Silent arithmetic errors | Overflow checks stay on in release builds; a run that panics fails alone and the program carries on |
| Vulnerable or abandoned libraries | The `audit` stage fails on any `cargo audit` finding (it led to replacing `chrono` with `jiff`) |

No test can show that there are no errors at all; these narrow where one could hide.

ThreadSanitizer was run once. It found a real start-up race in SQLite when two first connections open
together, now prevented. Its remaining reports were inside `tokio`, where it appears not to follow a
hand-over through the operating system's event queue; gating on it would need suppressions, so it is not a
stage. Safe Rust already rules out data races in this program's own code.

The live probe of the data sources now gates like every other job.

## Risks

| Risk | Plan |
|---|---|
| NSE, Yahoo and mfapi clients have no Rust library and can be refused (cookies, crumb, TLS fingerprint, datacenter IPs) | Probe them from a Windows runner first (M2). If a plain client is refused, use a browser-fingerprint TLS client. |
| These hosts are blocked in the development container | All live checks run in GitHub Actions |
| WinUI cannot be built on Linux | Keep the WinUI layer thin; put logic in `AIFRS.Core` |
| UI Automation on a hosted runner may be flaky | Stable `AutomationId`s, explicit waits, screenshots uploaded on failure |
| `setup.exe` is unsigned | Windows SmartScreen will warn ("More info" then "Run anyway"). No certificate is bought or created. |

## Working notes

- Branch: `aifrs-windows`. Finished work merges into `develop` (the user's instruction, 26 Dec 2026), not
  `main`. This session publishes no Release; see "Release" under "Needs the user".
- The gate is `python scripts/gate.py` (in `AIFRS_Windows/`); the `windows` stage runs in CI.
- Coverage floors: Rust 95% of lines, `AIFRS.Core` 98%, set at what is reached. What the floors leave
  uncovered is mostly error branches that need a failing disk, database or operating system to reach
  (run `cargo llvm-cov --show-missing-lines` for the list). The WinUI project is not measured; the
  installed-app journeys exercise it.
- One AIFRS runs at a time for each data folder (a second launch brings the first forward, and the
  backend locks the folder). A backend that stops is started again, up to three times. Its error output
  is kept in `engine.log` beside the database. The Windows job object is excluded from the .NET
  figure and checked by the installed-app test that kills the app.

## Needs the user

- **GitHub Actions is not starting jobs** (seen 27 December 2026): "recent account payments have failed
  or your spending limit needs to be increased". Fix under GitHub Settings, Billing and plans. Until
  then no pull request can be merged, because every check must be green. Work goes on, checked on
  Linux only. On `develop` at the #24 merge, `test (rust)` also failed once: the what-if speed check took
  943 ms against its 500 ms limit (250 to 370 ms in earlier runs). The limit is unchanged; re-run that job.
- **Try your own statement** in the installed app (phase 7). Only invented statements have been read. Do not
  put a real statement in the repository, a pull request or a chat.
- **Try a fund house's file** you download yourself (phase 6). Apart from PPFAS's and Tata's, no house's real
  file has been tried; the app lists what it finds before using it.
- **Release (the plan's last step).** 0.1.0 was published on 27 December 2026 from `bdc1a8b`, after you pushed its
  tag. The repository is private, so only people with access to it can download it. Its tasks:
  - [x] R.a Confirm that every phase is done, or that you decided to leave it out
  - [x] R.b Build and test `setup.exe` from the final commit on `develop`, with every check green
  - [x] R.c Publish that exact file, with its SHA-256 checksum, what is new, the known limits, the SmartScreen
    warning, and the notice that reports are AI-generated and not financial advice under SEBI's rules
  - [x] R.d Download it from the release page and confirm that it matches the tested file

  Pushing a tag `aifrs-v<version>` on a commit of `develop` runs `.github/workflows/aifrs-release.yml`. It builds
  nothing: `scripts/release.py` checks the version, the branch and every check, publishes the tested `setup.exe`
  with `RELEASE_NOTES.md` after downloading it back and comparing, and otherwise leaves at most a draft. A download
  from the release page is still to be checked by hand. The tested file is the `aifrs-setup` artifact of the
  "AIFRS Windows" run on that commit; it expires after 7 days, and a re-run builds a different file. The installed
  tests fetch 0.1.0 and 0.1.1 from their releases to test updating over them, so those releases must stay.
- **Main follows releases (your standing rule, passed on by the orchestrator on 28 December 2026).** In your
  words: "when you are releasing a final version, merge the develop branch into the main so that they are in
  sync, and any other changes that happens after the release goes into the develop branch until the next
  release."
  - A release still needs your own word each time.
  - Order: the tag's release workflow succeeds, then the very commit that was released is merged from
    `develop` into `main`, through a pull request with a merge commit, once its checks are green. `main` and
    `develop` then hold the same files. If other work has reached `develop` meanwhile, only the released
    commit goes to `main`.
  - Between releases nothing goes to `main`; every pull request keeps going to `develop`.
  - The orchestrator does the merge into `main`, so that it is done once. The builder merges only its own
    pull requests into `develop`.
- **Release 0.1.1.** You asked for it once the faults you saw in 0.1.0 were fixed. It fixes them (values at the
  pointer, screens that follow the window, menu icons, Indian rupee grouping and smaller ones) without a restyle,
  which follows separately.
  Published on 27 December 2026 from `b2b93e3`.
- **0.2.0, the redesign.** Built from your notes on the screens. It is not tagged or published until you say so.
- Optional: open the gazette notification of 25 March 2026 and confirm the 4% inflation target; it was read
  only through search results (see phase 2).

- **Before publishing**: Yahoo's and NSE's terms reportedly forbid automated collection (see "Data
  sources and their terms"). Read them and decide whether to publish, ask permission or use a licensed
  source. Separately, ask a lawyer whether offering the app needs SEBI registration.
- **Look at the screens.** The installed tests print small pictures of them to their job's log, and these have been
  looked at, on a test machine at 100% display scaling only. Scaling of 125% to 175% is imitated by window sizes,
  not tested.
- **Try a real AI provider** with your own key, and the OpenRouter sign-in. Both are tested only against
  stand-ins.
- Read the SmartScreen note: `setup.exe` is unsigned, so Windows will warn.
- "Sign in with ChatGPT" is **not built**. OpenAI's documentation pages are blocked from the development
  environment, and search results give only parts of the flow (PKCE S256, a `127.0.0.1` redirect,
  `client_id=dynamic_agent_client` on first use). Code written from fragments could not be verified, so
  none was. To add it: allow `developers.openai.com` for the development session, then test with a real
  ChatGPT account.

## Deliberate differences from the web app

- SQLite instead of Postgres; no Docker.
- Rupee amounts are grouped the Indian way (₹37,00,000) everywhere; the Python backend groups in thousands.
  The parity checks compare numbers, not this text.
- Risk is measured against each year's 91-day Treasury bill yield instead of a flat 6%, debt's assumed
  return follows today's bond yield, and inflation starts from the latest official figure. Sharpe and Sortino
  ratios, the scores built on them and the chance of reaching a goal can differ from the web app's.
- The report provider is chosen in the app; no `.env` file or `GEMINI_API_KEY` variable.
- LLM timeout is 180 s (was 90 s), since current reasoning models can take longer.
- A dividend yield is shown from Yahoo's fraction. The Python code multiplies Yahoo's percentage by 100
  again, showing 0.49% as 49%.
- AI text that reads as advice (a buy/sell/hold call, a price target, a promised return) is discarded and
  the plain report used instead.
- Funds are selected by this app's own rules (Phase 9): an equity limit for each risk level, a split by
  company size, a 20% limit on any one equity fund category, spread and safety rules for debt, no shares
  within a year, no themes under five years, gold judged on its whole history with silver left out. The
  parity tests run the web app's rules, which the engine keeps for comparison.
- Where the Python code's order of equal-ranked items was arbitrary (sets, unstable sorts), the Rust
  order is deterministic.

## Decided overnight

27 December 2026. Where something was open, the choice that is safest for the person's money and
easiest to undo was taken.

### Correctness fixes from a live test of 0.1.1

| Fault | Cause | Change | Checked by |
|---|---|---|---|
| Rate and inflation rows showed 0% or 1% | A fraction printed as a percentage | Fixed in the redesign; now a test that a return target keeps one chance at any inflation | Rust and app tests |
| Gold tick box did nothing | Gold funds came in with the other funds | Left out unless gold is chosen; ticked to begin with; a report with no gold says whether by choice or by which limit, naming the nearest | Tests that failed first |
| "100% chance" for a target below the money put in | No rule for it | "needs no growth" where the chance is 100%, the number with those words where money can still be lost; cards, text, rate rows, plans, export and the AI's figures | End-to-end and app tests |
| One fund with two Sharpe ratios | Lists used the full history, tables the last year | Both use the history; every figure says its period | App test |
| Sharpe 3487 for a liquid fund | Divided by almost no movement | "n/a" below 1% a year of swings, for funds and whole portfolios, on screen and to the AI | App and Rust tests |
| "After costs and tax" read as the return after tax | The line counts rebalancing only | Renamed, with a sentence saying what is not in it; "less than 0.01 points" when nothing shows | Hand-worked example in `tax.rs`; app test |
| "AI-generated" on a report written without AI | One disclaimer for both | A report no AI wrote ends with the same statements under "written without AI" (`legal/DISCLAIMER_NO_AI.txt`); AI reports and the app's own screens keep "AI-generated overview" | Disclaimer tests |
| The AI wrote amounts its own way | It was given bare numbers | Amounts and chances are sent written out, to be copied | Rust test |

Left for the fund selection change: the score still ranks funds that barely move by their ratios.
Changing that changes which funds are picked. Ranking is by order, so a huge ratio counts no more
than a slightly larger one.

Differences from the Python app, on purpose: the sentence for gold that was not ticked.

### Windows 11 look (in progress)

The user asked for a modern Windows 11 look and, at the top of the results, a clearly readable
portfolio table. It is titled "Suggested portfolio", not "Recommended", with "illustrative" and
"not financial advice" in the line under it, to keep to the SEBI wording rules. The "75 / 25" card is
gone: the coloured bar straight under the cards says the same with labels. Points 6 to 15 are the
ones agreed from the live test.

- [x] Suggested portfolio first, grouped with subtotals; copied and saved reports start with it
- [x] One colour each for equity, debt and gold; high contrast; summary cards with icon and edge
- [x] Menu that adapts, minimum and first window size, quieter bottom bar. The reading width now holds
      running text only: the first Windows pictures showed a third of a maximised window empty, the
      fault the person reported in 0.1.0. Charts, tables and cards use the width, and the portfolio's
      classes stand side by side on a wide window
- [x] After the first Windows run: dates read "28 Dec 2026" whatever Windows' region; History names a
      yearly target; a 0% chance adds what the simulations typically earned a year; a stopped run drops
      the note on waiting; without amounts the share stands at the right edge; the first screen is a
      sentence to a paragraph; the form pairs its boxes; fund code numbers are left out of the table
- [x] Small chances read "less than 1%"; "0%" says what to try
- [x] 6: goal form order, one "Assumptions" line, messages under their fields, last values kept
- [x] Progress: time passed, step of 4, what takes the time, Cancel that stops the run. No "typical
      length" in minutes: none has been measured, and a guess would mislead
- [x] 8, 15: report after the table without repeating it; sources folded; chart line colours
- [x] 10: history shows horizon, risk, target and mix; whole row opens; filter past eight
- [x] 11 to 13: empty states, one AI setup offer, fund file search and order
- [x] Narrow tables show every column, row by row, instead of scrolling; risk chart read-out only
      near a dot, beside it, with the dot circled. The user saw no read-out on their PC and the cause
      was not reproduced here (no Windows); the pointer-leaving handling is also hardened
- [x] First-time walk-through test with a picture after each step (written; not yet run, see
      "Needs the user": Windows CI is not starting)

Not done: the pictures in the job log use the stand-in's short fund names; long names and five or six
holdings have not been pictured (the stand-in's schemes are matched by name across many tests).
Nothing on this list has been seen on Windows yet.

The what-if speed check (story 4.1) is now judged on the fastest of five timings after a warm-up,
all printed, because one timing on a shared runner read 943 ms for code that takes 250 to 370 ms.
The 500 ms limit is unchanged; six times the work still fails it on the development machine.
