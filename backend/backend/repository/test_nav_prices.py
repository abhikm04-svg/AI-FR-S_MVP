from datetime import date

from backend.repository.nav_prices import get_nav_series_batch

EPOCH = date(1970, 1, 1)


async def _seed(pool, code, navs):
    async with pool.acquire() as conn:
        await conn.execute(
            "INSERT INTO mf_schemes (scheme_code, scheme_name) VALUES ($1, $2)", code, f"Scheme {code}"
        )
        await conn.executemany(
            "INSERT INTO mf_nav_prices (scheme_code, nav_date, nav) VALUES ($1, $2, $3)",
            [(code, d, n) for d, n in navs],
        )


async def test_returns_ascending_epoch_days_and_navs_per_scheme(db_pool):
    await _seed(db_pool, "100", [(date(2024, 1, 3), 12.5), (date(2024, 1, 1), 10.0), (date(2024, 1, 2), 11.0)])
    await _seed(db_pool, "200", [(date(2024, 1, 2), 50.0)])

    result = await get_nav_series_batch(db_pool, ["100", "200"], date(2024, 1, 1))

    first_day = (date(2024, 1, 1) - EPOCH).days
    assert result["100"] == ([first_day, first_day + 1, first_day + 2], [10.0, 11.0, 12.5])
    assert result["200"] == ([first_day + 1], [50.0])


async def test_only_rows_on_or_after_since_are_returned(db_pool):
    await _seed(db_pool, "100", [(date(2023, 12, 31), 9.0), (date(2024, 1, 1), 10.0), (date(2024, 1, 2), 11.0)])

    _, navs = (await get_nav_series_batch(db_pool, ["100"], date(2024, 1, 1)))["100"]

    assert navs == [10.0, 11.0]


async def test_codes_without_rows_are_omitted_and_no_codes_is_empty(db_pool):
    await _seed(db_pool, "100", [(date(2024, 1, 1), 10.0)])

    assert set(await get_nav_series_batch(db_pool, ["100", "999"], date(2024, 1, 1))) == {"100"}
    assert await get_nav_series_batch(db_pool, [], date(2024, 1, 1)) == {}
    assert await get_nav_series_batch(db_pool, ["100"], date(2030, 1, 1)) == {}
