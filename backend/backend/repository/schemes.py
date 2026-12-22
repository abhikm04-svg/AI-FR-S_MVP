"""mf_schemes read queries used by the researcher node."""
from __future__ import annotations

import asyncpg

# A scheme whose newest NAV is older than this (relative to the newest NAV
# anywhere in the catalog) has been closed, merged or stopped reporting, and
# shouldn't be recommended.
STALE_NAV_DAYS = 10


async def get_direct_growth_schemes(pool: asyncpg.Pool) -> dict[str, str]:
    """Returns {scheme_code: scheme_name} for active Direct+Growth schemes."""
    async with pool.acquire() as conn:
        rows = await conn.fetch(
            """
            SELECT scheme_code, scheme_name
            FROM mf_schemes
            WHERE is_direct_growth = TRUE
              AND (last_nav_date IS NULL
                   OR last_nav_date >= (SELECT max(last_nav_date) FROM mf_schemes) - $1::int)
            """,
            STALE_NAV_DAYS,
        )
    return {r["scheme_code"]: r["scheme_name"] for r in rows}


async def get_scheme_categories(pool: asyncpg.Pool) -> dict[str, str]:
    """{scheme_code: AMFI category} for schemes where one was captured."""
    async with pool.acquire() as conn:
        rows = await conn.fetch(
            "SELECT scheme_code, scheme_category FROM mf_schemes "
            "WHERE is_direct_growth = TRUE AND scheme_category IS NOT NULL"
        )
    return {r["scheme_code"]: r["scheme_category"] for r in rows}
