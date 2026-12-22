"""Goal-outcome Monte Carlo: stationary bootstrap of the portfolio's own
monthly returns, so volatility clustering and fat tails in the backtest window
carry into the simulated futures. The window can be a short bull run, so its
average return is capped at a long-run assumption before it is compounded over
years (see cap_annual_return)."""
from __future__ import annotations

import hashlib
from dataclasses import dataclass
from typing import Optional

import numpy as np
import pandas as pd

from backend.data.models import GoalOutcome

DEFAULT_PATHS = 5000
MEAN_BLOCK_MONTHS = 6
MIN_MONTHLY_RETURNS = 24
MAX_HORIZON_YEARS = 40.0


@dataclass(frozen=True)
class SimulationResult:
    paths: int
    months: int
    p10_multiple: float
    p50_multiple: float
    p90_multiple: float
    probability_of_loss: float
    probability_of_target: Optional[float]


def seed_from(text: str) -> int:
    return int(hashlib.sha256(text.encode()).hexdigest()[:8], 16)


def monthly_returns(curve: pd.Series) -> np.ndarray:
    curve = curve.dropna()
    month_ends = curve.groupby(curve.index.to_period("M")).tail(1)
    return month_ends.pct_change().dropna().to_numpy()


def annual_return_pct(returns: np.ndarray) -> float:
    """What monthly returns compound to over a year, in percent."""
    return float(np.expm1(12 * np.log1p(returns).mean()) * 100)


def cap_annual_return(returns: np.ndarray, ceiling_pct: float) -> np.ndarray:
    """Shifts monthly returns down, never up, so they compound to no more than
    ceiling_pct a year. The swings from month to month are kept."""
    log_returns = np.log1p(returns)
    excess = log_returns.mean() - np.log1p(ceiling_pct / 100) / 12
    return np.expm1(log_returns - excess) if excess > 0 else returns


def simulate(
    returns: np.ndarray,
    years: float,
    target_multiple: Optional[float] = None,
    n_paths: int = DEFAULT_PATHS,
    mean_block_months: int = MEAN_BLOCK_MONTHS,
    seed: int = 0,
) -> Optional[SimulationResult]:
    returns = np.asarray(returns, dtype=float)
    if len(returns) < MIN_MONTHLY_RETURNS or years <= 0:
        return None

    months = max(1, round(min(years, MAX_HORIZON_YEARS) * 12))
    n = len(returns)
    rng = np.random.default_rng(seed)
    restart_prob = 1.0 / mean_block_months

    idx = rng.integers(0, n, size=n_paths)
    terminal = np.ones(n_paths)
    for _ in range(months):
        terminal *= 1.0 + returns[idx]
        restart = rng.random(n_paths) < restart_prob
        idx = np.where(restart, rng.integers(0, n, size=n_paths), (idx + 1) % n)

    p10, p50, p90 = np.percentile(terminal, [10, 50, 90])
    return SimulationResult(
        paths=n_paths,
        months=months,
        p10_multiple=float(p10),
        p50_multiple=float(p50),
        p90_multiple=float(p90),
        probability_of_loss=float((terminal < 1.0).mean()),
        probability_of_target=(
            float((terminal >= target_multiple).mean()) if target_multiple is not None else None
        ),
    )


def goal_outcome(
    curve: pd.Series,
    horizon_years: float,
    seed_text: str,
    capital: Optional[float] = None,
    target_amount: Optional[float] = None,
    target_return_pct: Optional[float] = None,
    n_paths: int = DEFAULT_PATHS,
    return_ceiling_pct: Optional[float] = None,
) -> Optional[GoalOutcome]:
    """Simulates the investor's horizon. The target is, in order of preference,
    the rupee amount they named (needs `capital` to turn into a multiple), or
    their stated annual return compounded over the horizon. return_ceiling_pct
    is the most the portfolio is assumed to earn a year."""
    target_multiple: Optional[float] = None
    description = "No target to test: showing the range of outcomes only"
    if target_amount and capital and capital > 0:
        target_multiple = target_amount / capital
        description = f"Reach ₹{target_amount:,.0f} from ₹{capital:,.0f}"
    elif target_return_pct is not None and target_return_pct > 0:
        horizon = min(horizon_years, MAX_HORIZON_YEARS)
        target_multiple = (1 + target_return_pct / 100) ** horizon
        description = f"Earn {target_return_pct:g}% a year for {horizon:g} years"

    history = monthly_returns(curve)
    returns = history
    if return_ceiling_pct is not None and history.size:
        returns = cap_annual_return(history, return_ceiling_pct)
    result = simulate(returns, horizon_years, target_multiple, n_paths=n_paths, seed=seed_from(seed_text))
    if result is None:
        return None

    outcome = GoalOutcome(
        history_return_pct=round(annual_return_pct(history), 2),
        assumed_return_pct=round(annual_return_pct(returns), 2),
        horizon_years=round(min(horizon_years, MAX_HORIZON_YEARS), 2),
        target_description=description,
        probability_of_target=(
            round(result.probability_of_target, 3) if result.probability_of_target is not None else None
        ),
        probability_of_loss=round(result.probability_of_loss, 3),
        p10_multiple=round(result.p10_multiple, 3),
        p50_multiple=round(result.p50_multiple, 3),
        p90_multiple=round(result.p90_multiple, 3),
        paths=result.paths,
    )
    if capital and capital > 0:
        outcome.start_value_inr = round(capital, 2)
        outcome.p10_inr = round(capital * result.p10_multiple, 2)
        outcome.p50_inr = round(capital * result.p50_multiple, 2)
        outcome.p90_inr = round(capital * result.p90_multiple, 2)
        if target_amount:
            outcome.target_inr = round(target_amount, 2)
        elif target_multiple is not None:
            outcome.target_inr = round(capital * target_multiple, 2)
    return outcome
