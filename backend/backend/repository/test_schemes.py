from datetime import date

from backend.repository.schemes import STALE_NAV_DAYS, get_direct_growth_schemes, get_scheme_categories

NEWEST = date(2025, 6, 30)


async def _add(pool, code, direct_growth=True, last_nav_date=NEWEST, category=None):
    async with pool.acquire() as conn:
        await conn.execute(
            "INSERT INTO mf_schemes (scheme_code, scheme_name, is_direct_growth, last_nav_date, scheme_category) "
            "VALUES ($1, $2, $3, $4, $5)",
            code, f"Scheme {code}", direct_growth, last_nav_date, category,
        )


async def test_only_active_direct_growth_schemes_are_returned(db_pool):
    await _add(db_pool, "1")
    await _add(db_pool, "2", direct_growth=False)
    await _add(db_pool, "3", last_nav_date=date(2025, 6, 30 - STALE_NAV_DAYS))
    await _add(db_pool, "4", last_nav_date=date(2025, 6, 30 - STALE_NAV_DAYS - 1))

    schemes = await get_direct_growth_schemes(db_pool)

    assert schemes == {"1": "Scheme 1", "3": "Scheme 3"}


async def test_a_scheme_not_yet_synced_is_not_treated_as_stale(db_pool):
    await _add(db_pool, "1")
    await _add(db_pool, "2", last_nav_date=None)

    assert set(await get_direct_growth_schemes(db_pool)) == {"1", "2"}


async def test_categories_are_returned_only_where_captured(db_pool):
    await _add(db_pool, "1", category="Debt Scheme - Liquid Fund")
    await _add(db_pool, "2", category=None)
    await _add(db_pool, "3", direct_growth=False, category="Equity Scheme - Large Cap Fund")

    assert await get_scheme_categories(db_pool) == {"1": "Debt Scheme - Liquid Fund"}
