import asyncio

from backend.data.models import UserPrefs
from backend.repository import sessions as repo

ALICE, BOB = "alice-0000-0001", "bob-00000-0002"


def _prefs(goal="Retirement"):
    return UserPrefs(
        instruments=["Stocks"], risk=("Conservative", "Moderate"), target_return="12", horizon="20 years",
        goal=goal, goal_type="retirement", horizon_years=20, capital=100000,
    )


async def test_a_session_round_trips_its_preferences(db_pool):
    row = await repo.create_session(db_pool, ALICE, _prefs())
    assert row["status"] == "pending"

    stored = await repo.get_session(db_pool, row["id"], ALICE)

    assert stored["goal"] == "Retirement"
    restored = UserPrefs.model_validate_json(stored["user_prefs"])
    assert restored == _prefs()


async def test_another_users_session_cannot_be_read(db_pool):
    row = await repo.create_session(db_pool, ALICE, _prefs())

    assert await repo.get_session(db_pool, row["id"], BOB) is None
    assert [r["id"] for r in await repo.list_sessions(db_pool, ALICE)] == [row["id"]]
    assert await repo.list_sessions(db_pool, BOB) == []


async def test_a_run_can_be_claimed_only_once_and_only_by_its_owner(db_pool):
    row = await repo.create_session(db_pool, ALICE, _prefs())

    assert await repo.claim_run(db_pool, row["id"], BOB) is None
    claimed = await repo.claim_run(db_pool, row["id"], ALICE)
    assert claimed["status"] == "running"
    assert await repo.claim_run(db_pool, row["id"], ALICE) is None


async def test_simultaneous_claims_have_exactly_one_winner(db_pool):
    row = await repo.create_session(db_pool, ALICE, _prefs())

    results = await asyncio.gather(*[repo.claim_run(db_pool, row["id"], ALICE) for _ in range(4)])

    assert sum(r is not None for r in results) == 1


async def test_claiming_clears_the_previous_error(db_pool):
    row = await repo.create_session(db_pool, ALICE, _prefs())
    async with db_pool.acquire() as conn:
        await conn.execute("UPDATE analysis_sessions SET error_message = 'old' WHERE id = $1", row["id"])

    claimed = await repo.claim_run(db_pool, row["id"], ALICE)

    assert claimed["error_message"] is None


async def test_running_sessions_are_counted_per_user(db_pool):
    first = await repo.create_session(db_pool, ALICE, _prefs())
    second = await repo.create_session(db_pool, ALICE, _prefs())
    other = await repo.create_session(db_pool, BOB, _prefs())
    for row, user in [(first, ALICE), (second, ALICE), (other, BOB)]:
        await repo.claim_run(db_pool, row["id"], user)
    await repo.update_status(db_pool, second["id"], "completed")

    assert await repo.count_running(db_pool, ALICE) == 1
    assert await repo.count_running(db_pool, BOB) == 1


async def test_update_status_records_the_error_message(db_pool):
    row = await repo.create_session(db_pool, ALICE, _prefs())

    await repo.update_status(db_pool, row["id"], "failed", "No fund passed the goal screen.")

    stored = await repo.get_session(db_pool, row["id"], ALICE)
    assert (stored["status"], stored["error_message"]) == ("failed", "No fund passed the goal screen.")


async def test_sessions_left_running_by_a_dead_process_are_failed_at_startup(db_pool):
    running = await repo.create_session(db_pool, ALICE, _prefs())
    pending = await repo.create_session(db_pool, ALICE, _prefs())
    await repo.claim_run(db_pool, running["id"], ALICE)

    assert await repo.fail_interrupted_sessions(db_pool) == 1

    assert (await repo.get_session(db_pool, running["id"], ALICE))["status"] == "failed"
    assert "restart" in (await repo.get_session(db_pool, running["id"], ALICE))["error_message"]
    assert (await repo.get_session(db_pool, pending["id"], ALICE))["status"] == "pending"
