"""Writes tests/fixtures/parity.json: what the Python backend answers for fixed inputs.

Run from anywhere with the backend's requirements installed:

    python AIFRS_Windows/quant/parity/generate.py

The Rust tests rebuild the same inputs and must give the same answers. Prices come from a
recipe both sides can follow exactly (NumPy's PCG64 stream, which the Rust port reproduces),
so the file holds recipes and answers, not price histories.
"""
from __future__ import annotations

import json
import math
import sys
from concurrent.futures import ProcessPoolExecutor
from dataclasses import asdict, is_dataclass
from datetime import date
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[2] / "backend"))

import numpy as np  # noqa: E402
import pandas as pd  # noqa: E402
from pydantic import BaseModel  # noqa: E402

from backend.agents.nodes import backtester  # noqa: E402
from backend.agents.nodes.analyst import RISK_SLABS, risk_bounds, shortlist  # noqa: E402
from backend.agents.nodes.researcher import compute_universe_metrics  # noqa: E402
from backend.analysis import goals, scoring  # noqa: E402
from backend.backtest import benchmark as bm  # noqa: E402
from backend.backtest import metrics, simulation  # noqa: E402
from backend.data.models import AssetRef, UserPrefs  # noqa: E402

END = pd.Timestamp("2026-06-30")
MARKET_SEED = 99
STOCK, FUND, GOLD = "Stocks", "Mutual Funds/ETFs", "Gold/Commodities"

# The app iterates a set of asset classes here, so the order of the resulting mix (and with it
# the order of some notes) changes from one Python process to the next. Rust always uses the
# order equity, debt, gold; pin Python to the same. The numbers are not affected.
_adjust_mix = scoring.adjust_mix


def _ordered_mix(ideal, available):
    mix = _adjust_mix(ideal, available)
    return {c: mix[c] for c in goals.ASSET_CLASSES if c in mix}


scoring.adjust_mix = _ordered_mix

# Equal scores (Sharpe ratios are capped, so they do occur) come out of pandas' default sort in
# an order that depends on the CPU. Rust keeps them in universe order; ask pandas for the same.
_sort_values = pd.Series.sort_values
pd.Series.sort_values = lambda self, *args, **kw: _sort_values(self, *args, **{"kind": "stable", **kw})


def prices(recipe: dict) -> pd.Series:
    """`days` calendar days up to `ends_before` days before END, weekends left out unless
    `daily`. Each step is drift + swing * (shared * market + own * noise), all uniform."""
    days = recipe["days"]
    market = np.random.default_rng(MARKET_SEED).random(5000)
    noise = np.random.default_rng(recipe["seed"]).random(days)
    last = END - pd.Timedelta(days=recipe.get("ends_before", 0))
    value, index, values = recipe.get("start", 100.0), [], []
    for i in range(days):
        day = last - pd.Timedelta(days=days - 1 - i)
        if day.dayofweek >= 5 and not recipe.get("daily"):
            continue
        shared = market[(day - pd.Timestamp("2014-01-01")).days]
        value *= 1.0 + recipe["drift"] + recipe["swing"] * (
            recipe["shared"] * (shared - 0.5) + recipe["own"] * (noise[i] - 0.5)
        )
        for jump_at, factor in recipe.get("jumps", []):
            if i == jump_at:
                value *= factor
        index.append(day)
        values.append(value)
    return pd.Series(values, index=pd.DatetimeIndex(index))


def recipe(seed, drift, swing, shared=0.3, own=0.9, days=3650, **more) -> dict:
    return dict(seed=seed, drift=drift, swing=swing, shared=shared, own=own, days=days, **more)


def clean(value):
    """Anything the backend returns, as plain JSON (NaN becomes null)."""
    if isinstance(value, BaseModel):
        return clean(value.model_dump())
    if is_dataclass(value) and not isinstance(value, type):
        return clean(asdict(value))
    if isinstance(value, dict):
        return {str(k): clean(v) for k, v in value.items()}
    if isinstance(value, pd.Series):
        return clean([[d.strftime("%Y-%m-%d"), v] for d, v in value.items()])
    if isinstance(value, (list, tuple, np.ndarray)):
        return [clean(v) for v in value]
    if isinstance(value, (bool, np.bool_)):
        return bool(value)
    if isinstance(value, (int, np.integer)):
        return int(value)
    if isinstance(value, (float, np.floating)):
        return None if math.isnan(value) else float(value)
    if isinstance(value, date):
        return value.isoformat()
    return value


# --- small pieces -----------------------------------------------------------------------


def random_streams() -> list:
    out = []
    for seed in (0, 1, 42, 2**31, 2**32 - 1):
        for n in (1, 2, 7, 119, 3 * 2**30):
            rng = np.random.default_rng(seed)
            # Odd counts leave half a 64-bit draw behind, which the next integers must use.
            out.append(
                dict(seed=seed, n=n, first=rng.integers(0, n, size=5), doubles=rng.random(4),
                     second=rng.integers(0, n, size=8))
            )
    return out


def formatting() -> dict:
    numbers = [0.0, 0.5, 1.5, 2.5, 2.675, 1.005, 0.125, -0.125, 0.375, 12.0, 6.5, 1e-5, 0.00012345, 123456.0,
               1234567.0, 999999.5, 0.1 + 0.2, -7.25, 1e21, 100.0, 1000.0, 33.333333333, 1234567.891, -1234.5, 999.5]
    return dict(
        numbers=numbers,
        round={str(d): [round(n, d) for n in numbers] for d in (0, 1, 2, 3, 4)},
        general=[f"{n:g}" for n in numbers],
        thousands=[f"{n:,.0f}" for n in numbers],
        whole=[f"{n:.0f}" for n in numbers],
        tenth=[f"{n:.1f}" for n in numbers],
    )


SERIES = {
    "equity": recipe(1, 0.0006, 0.05),
    "falling": recipe(2, -0.0008, 0.06),
    "liquid, every day": recipe(3, 0.00018, 0.0004, daily=True),
    "flat": recipe(4, 0.0, 0.0),
    "steady": recipe(4, 0.0002, 0.0),
    "14 months": recipe(5, 0.0005, 0.04, days=425),
    "a year and some days": recipe(6, 0.0005, 0.04, days=380),
    "60 days": recipe(6, 0.0005, 0.04, days=60),
    "too short": recipe(7, 0.0005, 0.04, days=30),
    "consolidated 1 to 100": recipe(8, 0.0002, 0.001, jumps=[[1200, 100.0]]),
    "split 10 to 1, then 5 to 1": recipe(9, 0.0005, 0.03, jumps=[[1000, 0.1], [2000, 0.2]]),
    "halved for real": recipe(10, 0.0005, 0.03, jumps=[[1500, 0.5]]),
    "crash off a whole ratio": recipe(11, 0.0005, 0.001, jumps=[[1500, 1 / 5.4]]),
}


def series_cases() -> list:
    out = []
    for name, how in SERIES.items():
        close = prices(how)
        rolled = metrics.rolling_returns(close)
        out.append(
            dict(
                name=name, recipe=how, rows=len(close), last=close.iloc[-1],
                adjusted=metrics.adjust_unit_changes(close).iloc[[0, len(close) // 3, len(close) // 2, -1]],
                risk=metrics.compute_risk_stats(close), score=metrics.score_inputs(close),
                rolling=dict(count=len(rolled), total=rolled.sum() if len(rolled) else 0.0),
                years=metrics.calendar_year_returns(close), curve=metrics.monthly_curve(close),
                monthly=simulation.monthly_returns(close),
            )
        )
    return out


def benchmark_cases() -> dict:
    s = {k: prices(v) for k, v in SERIES.items()}
    old = prices(recipe(12, 0.0005, 0.03, days=900, ends_before=2500))
    pairs = [("equity", "falling"), ("equity", "equity"), ("liquid, every day", "equity"), ("equity", "flat"),
             ("60 days", "equity"), ("14 months", "steady"), ("a year and some days", "liquid, every day")]
    peers = [recipe(100 + i, 0.0002 + i * 1e-5, 0.001, days=3650 - 150 * i, daily=i % 2 == 0) for i in range(14)]
    curve = bm.peer_median_curve([prices(p) for p in peers])
    short_peers = [dict(p, days=70) for p in peers]
    policies = []
    for mix in ({"equity": 50, "debt": 40, "gold": 10}, {"equity": 100}, {"debt": 100}, {"gold": 100},
                {"equity": 60, "debt": 0, "gold": 40}):
        for have in ("equity debt gold", "equity", "debt", "old equity", "old equity, gold", ""):
            legs = bm.Benchmarks(
                equity=old if have.startswith("old") else s["equity"] if "equity" in have else None,
                gold=s["14 months"] if "gold" in have else None,
                debt=curve if "debt" in have else None,
            )
            result = bm.policy_benchmark(mix, legs, s["falling"].index)
            policies.append(dict(mix=mix, have=have, curve=None if result is None else metrics.monthly_curve(result),
                                 rows=0 if result is None else len(result)))
    return dict(
        relative=[dict(asset=a, bench=b, stats=bm.benchmark_relative(s[a], s[b])) for a, b in pairs],
        peers=peers, peer_rows=len(curve), peer_curve=metrics.monthly_curve(curve),
        too_few_peers=bm.peer_median_curve([prices(p) for p in peers[:9]]),
        short_peers=short_peers, short_peer_curve=bm.peer_median_curve([prices(p) for p in short_peers]),
        old=recipe(12, 0.0005, 0.03, days=900, ends_before=2500), policies=policies,
    )


def prefs(**changes) -> UserPrefs:
    base = dict(instruments=[FUND], risk="Aggressive", target_return="12", horizon="", goal="", goal_type="retirement",
                horizon_years=12.0, capital=1_000_000.0)
    return UserPrefs(**{**base, **changes})


def goal_cases() -> dict:
    grid = []
    for key, profile in goals.GOAL_PROFILES.items():
        for years in (0.5, 1, 2, 3, 3.5, 5, 6, 7, 7.5, 10, 12, 15, 20, 40):
            grid.append(
                dict(goal=key, label=profile.label, summary=profile.summary, years=years,
                     mix=goals.ideal_mix(profile, years), volatility=goals.volatility_cap_pct(profile, years),
                     drawdown=goals.drawdown_limit_pct(profile, years), history=goals.min_history_years(profile, years),
                     weights=goals.score_weights(profile, years))
            )
    wishes = [
        prefs(goal=text, goal_type=kind, horizon=horizon, horizon_years=years)
        for text in ("Rainy day buffer", "Retire early", "A flat in Pune", "Kid's college", "Monthly payout", "", "Wealth")
        for kind, horizon, years in (
            (None, "Short Term (<1 Yr)", None), ("nonsense", " medium term (3-5 yrs) ", 0.0),
            (None, "Long Term (5+ Yrs)", None), (None, "about 8.5 years", None), (None, "someday", None),
            ("retirement", "", 25.0),
        )
    ]
    resolved = []
    for p in wishes:
        r = goals.resolve_goal(p)
        resolved.append(dict(prefs=p, goal=r.profile.key, years=r.horizon_years))
    targets = ["12", "30+", "about 7.5%", "", "none"]
    return dict(
        grid=grid, resolved=resolved, targets=[dict(text=t, value=goals.target_return_pct(t)) for t in targets],
        long_run=goals.LONG_RUN_RETURN_PCT,
        risks=[dict(risk=r, cap=risk_bounds(r)[1]) for r in (*RISK_SLABS, "unknown", ("Conservative", "Aggressive"))],
    )


NAMES = [
    # (ticker, name, instrument type, category)
    ("RELIANCE.NS", "Reliance Industries", STOCK, None),
    ("GOLDBEES.NS", "GOLDBEES (ETF)", GOLD, None),
    *((f"{s}.NS", f"{s} (ETF)", FUND, None) for s in (
        "NIFTYBEES", "GOLDBEES", "TATSILV", "SLVRETF", "BIRLALIQID", "EBBETF0430", "GSEC10IETF", "CASHIETF", "BANKBEES",
        "PSUBNKBEES", "HEALTHIETF", "ITBEES", "IT", "SBIIT", "QUALITY30", "MOM100", "MAKEINDIA", "NIFITETF", "LIQUIDBEES",
        "TBILLETF", "SDL26BEES", "CPSEETF", "EVINDIA", "CONSUMBEES", "JUNIORBEES", "ALPHA")),
    *(("100", name, FUND, category) for name, category in (
        ("SBI Gold Fund - Direct Plan - Growth", "Other Scheme - FoF Domestic"),
        ("World Gold Mining Fund - Direct - Growth", "Other Scheme - FoF Overseas"),
        ("Any Commodities Fund", "Commodity Funds"),
        ("Old Income Plan", "Income"),
        ("Liquid Fund - Direct Plan - Growth", "Debt Scheme - Liquid Fund"),
        ("Liquid Fund - Direct Plan - Growth", None),
        ("Banking & PSU Fund", None), ("Banking and PSU Fund", ""), ("Nifty SDL Apr 2027 Index Fund", "Other Scheme - Index Funds"),
        ("CRISIL IBX 50:50 Gilt Plus SDL", "Other Scheme - Index Funds"), ("Nifty G-Sec Sep 2032", "Other Scheme - Index Funds"),
        ("Arbitrage Fund - Direct - Growth", "Hybrid Scheme - Arbitrage Fund"),
        ("Conservative Hybrid Fund", "Hybrid Scheme - Conservative Hybrid Fund"),
        ("Aggressive Hybrid Fund", "Hybrid Scheme - Aggressive Hybrid Fund"),
        ("Balanced Advantage Fund", "Hybrid Scheme - Dynamic Asset Allocation or Balanced Advantage"),
        ("Multi - Asset Allocation Fund", "Other Scheme - FoF Domestic"), ("Equity Savings Fund", None),
        ("Fixed Maturity Plan - Series 12", "Debt Scheme - Fixed Term"), ("Interval Income Fund", "Debt Scheme"),
        ("Quarterly FMP", None), ("1100 Days Plan", None), ("Capital Protection Oriented Fund", None),
        ("Retirement Savings Fund", "Solution Oriented Scheme - Retirement Fund"),
        ("Children's Gift Fund", None), ("Goal 2040 Fund", "Life Cycle Funds"), ("Bal Fund", "Children's Fund"),
        ("ELSS Tax Saver Fund", "Equity Scheme - ELSS"), ("Long Term Taxsaver", None),
        ("Pharma Fund", "Equity Scheme - Sectoral/ Thematic"), ("Business Cycle Fund", "Thematic Funds"),
        ("Flexi Cap Fund", "Equity Scheme - Flexi Cap Fund"), ("Small Cap Fund", "Equity Scheme - Small Cap Fund"),
        ("Nifty Midcap 150 plus G-Sec Index", None), ("Momentum 50 GSec Blend", None), ("SILVER ETF FoF", None),
        ("Floating Rate Fund", None), ("T-Bill Fund", None), ("Life Cycle Plan", None),
    )),
]


def name_cases() -> list:
    return [
        dict(ticker=t, name=n, instrument_type=i, category=c, asset_class=scoring.classify_asset(t, n, i, c),
             thematic=scoring.is_thematic_fund(t, c),
             investable=[scoring.is_investable_fund(n, c, years) for years in (2.0, 10.0)])
        for t, n, i, c in NAMES
    ]


def simulation_cases() -> list:
    curve = prices(SERIES["equity"])
    young = prices(SERIES["14 months"])
    out = []
    for name, series, args in (
        ("amount", curve, dict(horizon_years=10, capital=5e5, target_amount=2e6, target_return_pct=12.0)),
        ("return", curve, dict(horizon_years=2.4, capital=5e5, target_return_pct=12.0)),
        ("return without capital", curve, dict(horizon_years=60, target_amount=2e6, target_return_pct=9.5)),
        ("no target", curve, dict(horizon_years=0.01, capital=0.0, target_return_pct=0.0)),
        ("capped", curve, dict(horizon_years=25, capital=1234567.0, return_ceiling_pct=6.25)),
        ("no horizon", curve, dict(horizon_years=0)),
        ("too little history", young, dict(horizon_years=5)),
    ):
        args = {"return_ceiling_pct": 1000.0, **args}  # Rust always takes a ceiling
        out.append(dict(name=name, series="14 months" if series is young else "equity", args=args,
                        outcome=simulation.goal_outcome(series, seed_text=name, **args)))
    return out


# --- the whole pipeline -------------------------------------------------------------------


def universe() -> list[dict]:
    """Funds, ETFs, stocks and gold with a spread of ages, risks and near-duplicates."""
    out = []

    def add(ticker, name, kind, category, how, on_request=False):
        out.append(dict(asset=dict(ticker=ticker, name=name, instrument_type=kind, category=category), recipe=how,
                        on_request=on_request))

    for i in range(14):
        add(f"10{i:02}", f"Liquid Fund {i} - Direct Plan - Growth", FUND, "Debt Scheme - Liquid Fund",
            recipe(200 + i, 0.00025 + 3e-6 * i, 0.0006 + 1e-4 * (i % 5), daily=True, days=3650 - 170 * (i % 7)))
    for i in range(16):
        add(f"20{i:02}", f"Flexi Cap Fund {i} - Direct Plan - Growth", FUND, "Equity Scheme - Flexi Cap Fund",
            recipe(300 + i, 0.00045 + 2e-5 * (i % 9), 0.026 + 0.0015 * (i % 6), shared=0.75, own=0.66, days=3650 - 230 * (i % 8)))
    for i in range(3):  # all but the same fund: only one of them should be held
        add(f"21{i:02}", f"Nifty Tracker {i} - Direct Plan - Growth", FUND, "Other Scheme - Index Funds",
            recipe(340 + i, 0.00085, 0.022, shared=1.0, own=0.03 * (i + 1)))
    for i in range(6):
        add(f"22{i:02}", f"Pharma Fund {i} - Direct Plan - Growth", FUND, "Equity Scheme - Sectoral/ Thematic",
            recipe(360 + i, 0.0010 + 2e-5 * i, 0.026, shared=0.4, own=0.9))
    for i in range(4):
        add(f"23{i:02}", f"Gold Fund {i} - Direct Plan - Growth", FUND, "Other Scheme - Gold ETF",
            recipe(380 + i, 0.0005 + 2e-5 * i, 0.03, shared=0.05 * i, own=0.9))
    for i in range(9):
        add(f"STOCK{i}.NS", f"Stock {i} Industries", STOCK, None,
            recipe(400 + i, 0.0006 + 5e-5 * i, 0.045 + 0.004 * i, shared=0.5, own=0.8, days=3650 - 400 * (i % 4)))
    for symbol, how in (("NIFTYBEES", recipe(420, 0.0005, 0.03, shared=1.0, own=0.05)), ("GOLDBEES", recipe(421, 0.0005, 0.03)),
                        ("BANKBEES", recipe(422, 0.0007, 0.035, shared=0.9, own=0.4)),
                        ("QUIETETF", recipe(423, 0.0002, 0.002)), ("NEWETF", recipe(424, 0.0005, 0.03, days=20)),
                        ("ONEDAY", recipe(425, 0.0005, 0.03, days=1)), ("NOPRICES", None)):
        kind = GOLD if symbol == "GOLDBEES" else FUND
        add(f"{symbol}.NS", f"{symbol} (ETF)", kind, None, how)
    # Only in the scenarios that name them.
    for i in range(3):
        add(f"24{i:02}", f"Bank Tracker {i} - Direct Plan - Growth", FUND, "Equity Scheme - Sectoral/ Thematic",
            recipe(430 + i, 0.0010, 0.022, shared=1.0, own=0.03 * (i + 1)), on_request=True)
    # Its prices stop a month after one of the out-of-sample test's starting dates.
    add("2500", "Closed Fund - Direct Plan - Growth", FUND, "Debt Scheme - Liquid Fund",
        recipe(440, 0.0003, 0.0005, days=2219, ends_before=1431), on_request=True)
    return out


INDICES = {
    bm.EQUITY_TR_PROXY: recipe(500, 0.0005, 0.03, shared=1.0, own=0.0),
    bm.EQUITY_BENCHMARK: recipe(501, 0.00045, 0.03, shared=1.0, own=0.0),
    bm.GOLD_BENCHMARK: recipe(421, 0.0005, 0.03),
}
YOUNG_PROXY = {**INDICES, bm.EQUITY_TR_PROXY: recipe(500, 0.0005, 0.03, days=700)}
ALL = [STOCK, FUND, GOLD]

SCENARIOS = [
    # name, preferences, indices, whether the universe's prices are at hand, days of history kept, only these tickers
    ("retirement in 12 years", dict(), "all", True, None),
    ("retirement in 25 years, everything allowed",
     dict(instruments=ALL, risk="Speculative / High Alpha", horizon_years=25.0, target_amount=2e7), "all", True, None),
    ("home in 2 years", dict(goal_type="home_purchase", horizon_years=2.0, target_return="30+"), "all", True, None),
    ("home in 6 years, no proxy", dict(goal_type="home_purchase", horizon_years=6.0, risk="Very Aggressive"), "young proxy", True, None),
    ("education, stocks only", dict(instruments=[STOCK], goal_type="child_education", horizon_years=14.0,
                                    risk="Speculative / High Alpha"), "all", True, None),
    ("wealth, stocks and gold", dict(instruments=[STOCK, GOLD], goal_type="wealth_creation", horizon_years=11.0,
                                     risk="Speculative / High Alpha", target_return="13"), "all", True, None),
    ("wealth, cautious investor", dict(goal_type="wealth_creation", risk="Conservative", horizon_years=8.0), "all", True, None),
    ("emergency fund", dict(goal_type="emergency_fund", horizon_years=1.0, target_return=""), "all", True, None),
    ("income", dict(goal_type="regular_income", horizon_years=5.0, target_return="7", capital=None), "all", True, None),
    ("no indices", dict(horizon_years=6.0), "none", True, None),
    ("prices no longer cached", dict(), "all", False, None),
    ("young market", dict(goal_type="emergency_fund", horizon_years=1.0), "all", True, 500),
    ("nothing qualifies", dict(instruments=[STOCK], goal_type="emergency_fund", horizon_years=1.0), "all", True, None),
    ("gold only, unknown band", dict(instruments=[GOLD, "Crypto"], risk="unknown", goal_type="wealth_creation"), "all", True, None),
    ("prices missing for the picks", dict(), "all", False, 0),
    ("too little shared history", dict(), "all", False, -40),
    ("modest target above the long run", dict(goal_type="wealth_creation", horizon_years=9.0, risk="Speculative / High Alpha",
                                              target_return="13.5"), "all", True, None),
    ("near-duplicates", dict(goal_type="wealth_creation", horizon_years=11.0, risk="Speculative / High Alpha"), "all", True, None,
     ["2100", "2101", "2102", "2400", "2401", "2402"]),
    ("one fund of each kind", dict(horizon_years=20.0), "all", True, None, ["1000", "2000", "2300"]),
    ("a fund that closed", dict(goal_type="emergency_fund", horizon_years=1.0), "all", True, None, ["1000", "2500"]),
    ("gold without indices", dict(instruments=[GOLD], goal_type="wealth_creation"), "none", True, None),
]


def run_scenario(scenario: tuple) -> dict:
    name, changes, which, cached, keep, *only = scenario
    only = only[0] if only else None
    members = [m for m in universe() if (m["asset"]["ticker"] in only if only else not m["on_request"])]
    p = prefs(**changes)
    assets = [AssetRef(**m["asset"]) for m in members if m["asset"]["instrument_type"] in p.instruments]
    recipes = {m["asset"]["ticker"]: m["recipe"] for m in members if m["recipe"]}
    if keep and keep > 0:
        recipes = {t: dict(r, days=min(r["days"], keep)) for t, r in recipes.items()}
    history = {a.ticker: prices(recipes[a.ticker]) for a in assets if a.ticker in recipes}
    scanned = compute_universe_metrics(assets, history)
    resolved = goals.resolve_goal(p)
    screen = scoring.screen_for_goal(scanned, resolved, risk_bounds(p.risk)[1], p.instruments)
    case = dict(name=name, prefs=p, indices=which, cached=cached, keep=keep, only=only, metrics=scanned,
                assessment=screen.assessment, message=scoring.no_match_message(screen.assessment))
    if not screen.eligible:
        return clean(case)
    picks = shortlist(screen.eligible)
    case["shortlist"] = picks
    held = {m.ticker: history[m.ticker] for m in picks}
    if keep == 0:
        held = {}
    elif keep and keep < 0:
        held = {t: s.iloc[keep:] for t, s in held.items()}
    table = {"all": INDICES, "young proxy": YOUNG_PROXY, "none": {}}[which]
    try:
        result = backtester.analyse(
            picks, screen.assessment, p, name, held, {t: prices(r) for t, r in table.items()}, assets,
            history if cached else None,
        )
        case["result"] = dict(shortlist=result.shortlist, assessment=result.assessment, positions=result.positions,
                              summary=result.summary)
    except backtester.BacktestError as exc:
        case["error"] = str(exc)
    return clean(case)


def pipeline_cases() -> dict:
    with ProcessPoolExecutor() as pool:
        scenarios = list(pool.map(run_scenario, SCENARIOS))
    return dict(universe=universe(), indices=INDICES, young_proxy=YOUNG_PROXY, scenarios=scenarios)


def main() -> None:
    fixture = clean(
        dict(random=random_streams(), formatting=formatting(), series=series_cases(), benchmark=benchmark_cases(),
             goals=goal_cases(), names=name_cases(), simulation=simulation_cases(), pipeline=pipeline_cases())
    )
    target = HERE.parent / "tests" / "fixtures" / "parity.json"
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(json.dumps(fixture, indent=0, ensure_ascii=False, allow_nan=False) + "\n", encoding="utf-8")
    print(f"wrote {target} ({target.stat().st_size // 1024} KB)")


if __name__ == "__main__":
    main()
