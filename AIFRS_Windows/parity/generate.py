"""Writes the golden fixtures the Rust backend is tested against, by running the
existing Python code on fixed, deterministic inputs.

    pip install -r ../backend/requirements.txt
    python parity/generate.py            # rewrite the fixtures
    python parity/generate.py --check    # fail if the committed ones differ

The only differences applied to Python's output are the wording substitutions in
NEUTRAL_WORDING (the Windows app does not say "recommended").
"""
from __future__ import annotations

import ast
import json
import math
import sys
from pathlib import Path

import numpy as np
import pandas as pd

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "backend"))

from backend.agents.nodes import backtester, researcher  # noqa: E402
from backend.agents.nodes.analyst import risk_bounds, shortlist  # noqa: E402
from backend.analysis import goals, scoring  # noqa: E402
from backend.backtest.metrics import adjust_unit_changes  # noqa: E402
from backend.data.models import AssetRef, UserPrefs  # noqa: E402

FIXTURES = ROOT / "AIFRS_Windows" / "backend" / "tests" / "fixtures"
END = pd.Timestamp("2026-06-30")
EPOCH = pd.Timestamp("1970-01-01")

NEUTRAL_WORDING = {
    "of the recommended mix": "of the target mix",
    "The recommended holdings": "The illustrative portfolio's holdings",
}

STOCK, FUND = "Stocks", "Mutual Funds/ETFs"

# ticker, name, instrument type, category, (drift, volatility), years, calendar
EQUITY, DEBT, GOLD = (0.13, 0.18), (0.068, 0.006), (0.10, 0.11)
ASSETS: list[tuple] = []
for i, word in enumerate("ALPHA BRAVO CHARLIE DELTA ECHO FOXTROT GOLF HOTEL".split()):
    drift, vol = [(0.16, 0.24), (0.12, 0.19), (0.20, 0.33), (0.08, 0.16),
                  (0.14, 0.28), (0.22, 0.45), (0.10, 0.14), (0.17, 0.21)][i]
    ASSETS.append((f"{word}IND.NS", f"{word.title()} Industries", STOCK, None, (drift, vol), 7.5 if i != 3 else 2.2, "B"))
for symbol, profile, years in [("NIFTYBEES", (0.12, 0.15), 9), ("JUNIORBEES", (0.14, 0.19), 9),
                               ("PSUBNKBEES", (0.19, 0.29), 8), ("ITBEES", (0.11, 0.22), 6),
                               ("PHARMABEES", (0.13, 0.17), 4), ("GOLDBEES", GOLD, 9),
                               ("SILVERBEES", (0.11, 0.24), 4.5), ("LIQUIDBEES", DEBT, 9)]:
    ASSETS.append((f"{symbol}.NS", f"{symbol} (ETF)", FUND, None, profile, years, "B"))
for i in range(12):
    kind = ["Liquid Fund", "Short Duration Fund", "Corporate Bond Fund", "Gilt Fund"][i % 4]
    profile = [(0.066, 0.004), (0.072, 0.018), (0.075, 0.022), (0.078, 0.048)][i % 4]
    ASSETS.append((f"1000{i:02d}", f"Sample {kind} {i} - Direct Plan - Growth", FUND,
                   f"Debt Scheme - {kind}", (profile[0] + 0.001 * (i // 4), profile[1]), 8.5, "D"))
for i in range(10):
    kind = ["Flexi Cap Fund", "Large Cap Fund", "Mid Cap Fund", "Small Cap Fund", "Sectoral Fund"][i % 5]
    profile = [(0.14, 0.15), (0.12, 0.13), (0.18, 0.20), (0.21, 0.24), (0.16, 0.27)][i % 5]
    category = "Equity Scheme - Sectoral/ Thematic" if kind == "Sectoral Fund" else f"Equity Scheme - {kind}"
    ASSETS.append((f"2000{i:02d}", f"Sample {kind} {i} - Direct Plan - Growth", FUND, category,
                   (profile[0] + 0.012 * (i // 5), profile[1]), 9 if i != 7 else 3.4, "D" if i % 2 else "B"))
ASSETS += [
    ("300001", "Sample Gold Fund - Direct Plan - Growth", FUND, "Other Scheme - FoF Domestic", GOLD, 8, "D"),
    ("300002", "Sample Balanced Advantage Fund - Direct Plan - Growth", FUND,
     "Hybrid Scheme - Dynamic Asset Allocation or Balanced Advantage", (0.11, 0.09), 8, "D"),
    ("300003", "Sample ELSS Tax Saver Fund - Direct Plan - Growth", FUND, "Equity Scheme - ELSS", (0.15, 0.16), 8, "D"),
    # A fund that barely moves but is not named like debt.
    ("300004", "Sample Savings Fund - Direct Plan - Growth", FUND, "Other Scheme - Other", (0.065, 0.005), 8, "D"),
]
BENCHMARKS = [("120716", (0.125, 0.15), 9, "D"), ("^NSEI", (0.112, 0.15), 10, "B"),
              ("GOLDBEES.NS", GOLD, 9, "B")]

SCENARIOS = {
    "retirement": dict(instruments=[STOCK, FUND], risk="Aggressive", target_return="12", goal_type="retirement",
                       horizon_years=25.0, capital=1_000_000.0, target_amount=20_000_000.0),
    "home": dict(instruments=[FUND, "Gold/Commodities"], risk="Conservative", target_return="9",
                 goal_type="home_purchase", horizon_years=2.0, capital=500_000.0),
    "emergency": dict(instruments=[FUND], risk="Ultra Conservative", target_return="6",
                      goal_type="emergency_fund", horizon_years=1.0),
    "stocks_only": dict(instruments=[STOCK], risk="Speculative / High Alpha", target_return="30+",
                        goal_type="wealth_creation", horizon_years=8.0),
    "education_range": dict(instruments=[STOCK, FUND, "Gold/Commodities"], risk=("Moderate", "Very Aggressive"),
                            target_return="14", goal_type="child_education", horizon_years=12.5,
                            capital=250_000.0),
    "income": dict(instruments=[FUND], risk="Moderate", target_return="8", goal_type="regular_income",
                   horizon_years=6.0),
}


def make_series(seed: int, drift: float, vol: float, years: float, calendar: str) -> pd.Series:
    start = END - pd.DateOffset(days=int(years * 365.25))
    index = (pd.bdate_range if calendar == "B" else pd.date_range)(start=start, end=END)
    per_year = 261 if calendar == "B" else 365
    rng = np.random.default_rng(seed)
    steps = rng.normal(drift / per_year, vol / math.sqrt(per_year), len(index))
    # A shared market fall in 2020 and rise after it, scaled by each asset's own volatility.
    shock = np.where((index >= "2020-02-20") & (index <= "2020-03-23"), -vol * 0.08, 0.0)
    recovery = np.where((index > "2020-03-23") & (index <= "2020-08-31"), vol * 0.015, 0.0)
    return pd.Series(np.round(100 * np.exp(np.cumsum(steps + shock + recovery)), 4), index=index)


def raw_prices() -> dict[str, pd.Series]:
    prices = {}
    for i, (ticker, _, _, _, (drift, vol), years, calendar) in enumerate(ASSETS):
        prices[ticker] = make_series(1000 + i, drift, vol, years, calendar)
    for i, (ticker, (drift, vol), years, calendar) in enumerate(BENCHMARKS):
        prices.setdefault(ticker, make_series(2000 + i, drift, vol, years, calendar))
    # A near-duplicate, a unit split (as AMFI publishes them), a consolidation and holiday gaps.
    prices["200005"] = (prices["200000"] * (1 + 0.0005 * np.sin(np.arange(len(prices["200000"]))))).dropna().round(4)
    split = prices["100000"].copy()
    split[split.index >= "2023-05-10"] = (split[split.index >= "2023-05-10"] / 10).round(4)
    prices["100000"] = split
    joined = prices["SILVERBEES.NS"].copy()
    joined[joined.index < "2024-01-15"] = (joined[joined.index < "2024-01-15"] / 100).round(4)
    prices["SILVERBEES.NS"] = joined
    gappy = prices["200001"]
    prices["200001"] = gappy[~((gappy.index >= "2022-03-01") & (gappy.index <= "2022-03-14"))]
    return prices


def clean(value):
    """JSON without NaN, with the wording substitutions applied."""
    if isinstance(value, dict):
        return {k: clean(v) for k, v in value.items()}
    if isinstance(value, (list, tuple)):
        return [clean(v) for v in value]
    if isinstance(value, str):
        for old, new in NEUTRAL_WORDING.items():
            value = value.replace(old, new)
        return value
    if isinstance(value, float) and not math.isfinite(value):
        return None
    return value


def dump(models) -> list:
    return [m.model_dump() for m in models]


def run_scenario(name: str, spec: dict, assets: list[AssetRef], prices: dict[str, pd.Series],
                 downloaded: dict[str, pd.Series]) -> dict:
    prefs = UserPrefs(goal=goals.GOAL_PROFILES[spec["goal_type"]].label,
                      horizon=f"{spec['horizon_years']:g} years", **spec)
    resolved = goals.resolve_goal(prefs)
    etf_gold = [a for a in assets if a.ticker.endswith(".NS") and ("GOLD" in a.ticker or "SILVER" in a.ticker)]
    universe = []
    for a in assets:
        if a.instrument_type == STOCK and STOCK in prefs.instruments:
            universe.append(a)
        elif a.instrument_type == FUND and FUND in prefs.instruments:
            if scoring.is_investable_fund(a.name, a.category, resolved.horizon_years):
                universe.append(a)
    if "Gold/Commodities" in prefs.instruments:
        replaced = {a.ticker: a.model_copy(update={"instrument_type": "Gold/Commodities"}) for a in etf_gold}
        universe = [replaced.get(a.ticker, a) for a in universe]
        universe += [r for t, r in replaced.items() if t not in {a.ticker for a in universe}]
    universe_prices = {a.ticker: prices[a.ticker] for a in universe}
    metrics = researcher.compute_universe_metrics(universe, universe_prices)
    _, user_cap = risk_bounds(prefs.risk)
    screen = scoring.screen_for_goal(metrics, resolved, user_cap, prefs.instruments)
    out = {
        "prefs": prefs.model_dump(mode="json"),
        "universe": dump(universe),
        "metrics": dump(metrics),
        "screen": screen.assessment.model_dump(),
        "eligible": [[m.ticker, m.goal_score] for m in screen.eligible],
        "no_match": scoring.no_match_message(screen.assessment),
    }
    if screen.eligible:
        picks = shortlist(screen.eligible)
        result = backtester.analyse(picks, screen.assessment, prefs, f"seed-{name}", universe_prices,
                                    downloaded, universe, universe_prices)
        out["result"] = {
            "shortlist": dump(result.shortlist),
            "assessment": result.assessment.model_dump(),
            "positions": dump(result.positions),
            "summary": result.summary.model_dump(),
        }
    return out


def pipeline_fixture() -> dict:
    raw = raw_prices()
    adjusted = {t: adjust_unit_changes(s) for t, s in raw.items()}
    assets = [AssetRef(ticker=t, name=n, instrument_type=k, category=c) for t, n, k, c, *_ in ASSETS]
    downloaded = {t: adjusted[t] for t, *_ in BENCHMARKS}
    return {
        "prices": {t: [[(d - EPOCH).days for d in s.index], [float(v) for v in s.to_numpy()]]
                   for t, s in raw.items()},
        "benchmarks": [t for t, *_ in BENCHMARKS],
        "scenarios": {n: run_scenario(n, spec, assets, adjusted, downloaded) for n, spec in SCENARIOS.items()},
    }


def random_fixture() -> list:
    """The draws of the goal simulation, in its order."""
    out = []
    for seed, n in [(0, 37), (1, 24), (123456789, 119), (4294967295, 3_000_000_000), (7, 1)]:
        rng = np.random.default_rng(seed)
        first = rng.integers(0, n, size=7)
        flags = rng.random(5)
        second = rng.integers(0, n, size=8)
        third = rng.random(3)
        out.append({"seed": seed, "n": n, "first": first.tolist(), "flags": flags.tolist(),
                    "second": second.tolist(), "third": third.tolist()})
    return out


def names_in_tests() -> list[str]:
    """The real scheme names, categories and symbols the Python scoring tests use."""
    tree = ast.parse((ROOT / "backend/backend/analysis/test_scoring.py").read_text(encoding="utf-8"))
    found = {n.value for n in ast.walk(tree) if isinstance(n, ast.Constant) and isinstance(n.value, str)}
    return sorted(s for s in found if 1 < len(s) < 120)


def classification_fixture() -> list:
    names = names_in_tests()
    categories = [None, "", "Income", "Debt Scheme - Liquid Fund", "Other Scheme - Gold ETF",
                  "Hybrid Scheme - Arbitrage Fund", "Equity Scheme - ELSS", "Solution Oriented Scheme - Retirement Fund",
                  "Equity Scheme - Sectoral/ Thematic", "Close Ended Schemes(Fixed Term Plan)"]
    categories += [n for n in names if "Scheme" in n]
    rows = []
    for i, text in enumerate(names):
        for category in [categories[i % len(categories)], categories[(i * 7 + 3) % len(categories)], None]:
            for ticker, instrument in [(str(100000 + i), FUND), (f"{text.replace(' ', '').upper()}.NS", FUND),
                                       (f"{text}.NS", STOCK)]:
                rows.append({
                    "ticker": ticker, "name": text, "instrument_type": instrument, "category": category,
                    "asset_class": scoring.classify_asset(ticker, text, instrument, category),
                    "thematic": scoring.is_thematic_fund(ticker, category),
                    "investable_2y": scoring.is_investable_fund(text, category, 2.0),
                    "investable_10y": scoring.is_investable_fund(text, category, 10.0),
                    "goal_from_text": goals.classify_goal_text(text),
                    "legacy_years": goals.legacy_horizon_years(text),
                })
    return rows


def main() -> int:
    check = "--check" in sys.argv[1:]
    stale = []
    for name, build in [("pipeline", pipeline_fixture), ("random", random_fixture),
                        ("classification", classification_fixture)]:
        text = json.dumps(clean(build()), separators=(",", ":"), ensure_ascii=False) + "\n"
        path = FIXTURES / f"{name}.json"
        if check:
            if not path.exists() or not same(json.loads(path.read_text(encoding="utf-8")), json.loads(text)):
                stale.append(path.name)
        else:
            path.write_text(text, encoding="utf-8")
            print(f"{path.name}: {len(text) // 1024} KB")
    if stale:
        print("The Python code no longer gives these fixtures:", *stale, sep="\n  ", file=sys.stderr)
        return 1
    return 0


# A capped assumed return sits on a rounding boundary; see backend/tests/parity.rs.
ON_A_ROUNDING_BOUNDARY = ("assumed_return_pct", 0.0100001)


def same(a, b) -> bool:
    """Equal, allowing for the last bits of floating point to differ between machines."""
    if isinstance(a, float) or isinstance(b, float):
        return isinstance(a, (int, float)) and isinstance(b, (int, float)) and math.isclose(a, b, rel_tol=1e-9)
    if isinstance(a, dict):
        return isinstance(b, dict) and a.keys() == b.keys() and all(
            (a[k] is not None and b[k] is not None and abs(a[k] - b[k]) <= ON_A_ROUNDING_BOUNDARY[1])
            if k == ON_A_ROUNDING_BOUNDARY[0] else same(a[k], b[k]) for k in a)
    if isinstance(a, list):
        return isinstance(b, list) and len(a) == len(b) and all(map(same, a, b))
    return a == b


if __name__ == "__main__":
    sys.exit(main())
