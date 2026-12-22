from concurrent.futures import ThreadPoolExecutor
from datetime import date, timedelta
from decimal import Decimal
from types import SimpleNamespace

import pytest

from backend.ingestion import nav_history
from backend.ingestion.nav_history import compute_delta

RAW = {
    "data": [
        {"date": "01-01-2024", "nav": "10.5000"},
        {"date": "02-01-2024", "nav": "10.6000"},
        {"date": "not-a-date", "nav": "10.7000"},
        {"date": "03-01-2024", "nav": "not-a-number"},
    ]
}


def test_new_scheme_keeps_all_entries_within_window():
    delta, latest = compute_delta("100001", RAW, last_nav_date=None)
    assert delta == [
        ("100001", date(2024, 1, 1), Decimal("10.5000")),
        ("100001", date(2024, 1, 2), Decimal("10.6000")),
    ]
    assert latest == (date(2024, 1, 2), Decimal("10.6000"))


def test_existing_scheme_keeps_only_rows_newer_than_last_nav_date():
    delta, latest = compute_delta("100001", RAW, last_nav_date=date(2024, 1, 1))
    assert delta == [("100001", date(2024, 1, 2), Decimal("10.6000"))]
    assert latest == (date(2024, 1, 2), Decimal("10.6000"))


def test_up_to_date_scheme_yields_no_delta_but_still_reports_latest():
    delta, latest = compute_delta("100001", RAW, last_nav_date=date(2024, 1, 2))
    assert delta == []
    assert latest == (date(2024, 1, 2), Decimal("10.6000"))


def test_malformed_entries_are_skipped_not_fatal():
    delta, latest = compute_delta("100001", RAW, last_nav_date=None)
    dates = [row[1] for row in delta]
    assert date(2024, 1, 3) not in dates  # bad nav value, skipped
    assert latest is not None  # bad entries didn't block finding a valid latest


def test_handles_missing_or_empty_data():
    assert compute_delta("100001", None, None) == ([], None)
    assert compute_delta("100001", {}, None) == ([], None)
    assert compute_delta("100001", {"data": []}, None) == ([], None)


def test_old_scheme_ten_year_cutoff_excludes_stale_entries():
    old_raw = {"data": [{"date": "01-01-2000", "nav": "5.0000"}]}
    delta, latest = compute_delta("100001", old_raw, last_nav_date=None)
    assert delta == []
    assert latest == (date(2000, 1, 1), Decimal("5.0000"))


def test_a_longer_window_backfills_rows_older_than_what_is_stored():
    today = date.today()
    inside = today - timedelta(days=365 * 9)  # inside ten years, outside the five an old run kept
    stored_first = today - timedelta(days=365 * 5)
    raw = {
        "data": [
            {"date": inside.strftime("%d-%m-%Y"), "nav": "8.0000"},
            {"date": stored_first.strftime("%d-%m-%Y"), "nav": "9.0000"},
            {"date": today.strftime("%d-%m-%Y"), "nav": "12.0000"},
            {"date": "01-01-2000", "nav": "1.0000"},
        ]
    }
    delta, _ = compute_delta("100001", raw, last_nav_date=today, first_nav_date=stored_first)
    assert delta == [("100001", inside, Decimal("8.0000"))]  # not the stored rows, not the year 2000

    delta, _ = compute_delta("100001", raw, last_nav_date=today)  # first date unknown: newer rows only
    assert delta == []


async def test_the_first_stored_date_of_each_scheme_is_read_in_one_query(db_pool):
    async with db_pool.acquire() as conn:
        await conn.execute("INSERT INTO mf_schemes (scheme_code, scheme_name) VALUES ('900001', 'A'), ('900002', 'B')")
        await conn.executemany(
            "INSERT INTO mf_nav_prices (scheme_code, nav_date, nav) VALUES ($1, $2, 10)",
            [("900001", date(2024, 1, 5)), ("900001", date(2024, 1, 3)), ("900002", date(2025, 6, 1))],
        )
    assert await nav_history.fetch_first_nav_dates(db_pool) == {"900001": date(2024, 1, 3), "900002": date(2025, 6, 1)}


def test_parse_entry_rejects_non_positive_nav():
    from backend.ingestion.nav_history import _parse_entry

    assert _parse_entry({"date": "18-12-2026", "nav": "0.00000"}) is None
    assert _parse_entry({"date": "18-12-2026", "nav": "-1"}) is None
    assert _parse_entry({"date": "18-12-2026", "nav": "NaN"}) is None
    assert _parse_entry({"date": "18-12-2026", "nav": "12.5"}) is not None


class _NoData:
    """mftool returns None for every failed request, including HTTP 429."""

    def get_scheme_historical_nav(self, code):
        return None


def test_pacer_spaces_calls_across_threads(monkeypatch):
    # A frozen clock: what each thread is told to sleep is then exact.
    sleeps = []
    monkeypatch.setattr(nav_history, "time", SimpleNamespace(monotonic=lambda: 100.0, sleep=sleeps.append))
    pacer = nav_history.Pacer(per_minute=600)  # one call every 0.1s
    with ThreadPoolExecutor(5) as pool:
        list(pool.map(lambda _: pacer.wait(), range(5)))
    assert sorted(sleeps) == pytest.approx([0.0, 0.1, 0.2, 0.3, 0.4])


def test_requests_stay_under_the_mfapi_rate_limit():
    assert nav_history.REQUESTS_PER_MINUTE < 300


async def test_every_attempt_is_paced_and_the_real_error_is_recorded(monkeypatch):
    waits = []
    monkeypatch.setattr(nav_history._pacer, "wait", lambda: waits.append(1))
    monkeypatch.setattr(nav_history._fetch_one_sync.retry, "sleep", lambda _: None)

    [result] = await nav_history.fetch_and_compute_deltas(_NoData(), ["100001"], {})

    assert len(waits) == 3  # one per attempt, so retries count against the limit too
    assert "100001" in result.error
    assert "RetryError" not in result.error
