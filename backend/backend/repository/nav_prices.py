"""The batched NAV read that replaces the app's old N+1 query loop
(plan.md Section 2, and the original bug in Application/app.py's
fetch_market_data). One round trip for the entire scheme universe instead
of one per scheme code.

A 10-year read of the whole catalog is ~4M rows, so the rows are folded into
one array pair per scheme inside Postgres rather than shipped (and wrapped in
a Python object each) one by one.
"""
from __future__ import annotations

from datetime import date

import asyncpg

# nav_date is returned as days since the Unix epoch (a plain int), which pandas
# turns into timestamps in one vectorised call.
NavArrays = tuple[list[int], list[float]]


async def get_nav_series_batch(
    pool: asyncpg.Pool, scheme_codes: list[str], since: date
) -> dict[str, NavArrays]:
    """Returns {scheme_code: (epoch_days, navs)} ascending by date, for every
    code with at least one row on or after `since`. Single round trip
    regardless of how many codes are requested.
    """
    if not scheme_codes:
        return {}

    async with pool.acquire() as conn:
        rows = await conn.fetch(
            """
            SELECT scheme_code,
                   array_agg(nav_date - DATE '1970-01-01' ORDER BY nav_date) AS days,
                   array_agg(nav::float8 ORDER BY nav_date) AS navs
            FROM mf_nav_prices
            WHERE scheme_code = ANY($1::text[]) AND nav_date >= $2
            GROUP BY scheme_code
            """,
            scheme_codes,
            since,
        )

    return {r["scheme_code"]: (list(r["days"]), list(r["navs"])) for r in rows}
