"""analysis_sessions CRUD -- the query-friendly index alongside the
LangGraph checkpointer (plan.md Section 2). The checkpointer remains the
source of truth for full graph state; this table is what makes "list my
past runs", status tracking, and reconstructing a session's UserPrefs to
(re)trigger a run possible.
"""
from __future__ import annotations

import uuid
from typing import Optional

import asyncpg

from backend.data.models import UserPrefs


async def create_session(pool: asyncpg.Pool, user_id: str, user_prefs: UserPrefs) -> dict:
    thread_id = str(uuid.uuid4())
    async with pool.acquire() as conn:
        row = await conn.fetchrow(
            """
            INSERT INTO analysis_sessions (thread_id, user_id, goal, user_prefs)
            VALUES ($1, $2, $3, $4::jsonb)
            RETURNING id, thread_id, status, created_at
            """,
            thread_id,
            user_id,
            user_prefs.goal,
            user_prefs.model_dump_json(),
        )
    return dict(row)


async def get_session(pool: asyncpg.Pool, session_id: uuid.UUID, user_id: str) -> Optional[dict]:
    """Scoped to the owner: another user's session id reads as 'not found'."""
    async with pool.acquire() as conn:
        row = await conn.fetchrow(
            "SELECT * FROM analysis_sessions WHERE id = $1 AND user_id = $2", session_id, user_id
        )
    return dict(row) if row else None


async def claim_run(pool: asyncpg.Pool, session_id: uuid.UUID, user_id: str) -> Optional[dict]:
    """Atomically moves a pending session to running. Returns None when it isn't
    the caller's or isn't pending, so a double-click can't start two runs."""
    async with pool.acquire() as conn:
        row = await conn.fetchrow(
            """
            UPDATE analysis_sessions
            SET status = 'running', error_message = NULL, updated_at = now()
            WHERE id = $1 AND user_id = $2 AND status = 'pending'
            RETURNING *
            """,
            session_id,
            user_id,
        )
    return dict(row) if row else None


async def count_running(pool: asyncpg.Pool, user_id: str) -> int:
    async with pool.acquire() as conn:
        return await conn.fetchval(
            "SELECT count(*) FROM analysis_sessions WHERE user_id = $1 AND status = 'running'", user_id
        )


async def list_sessions(pool: asyncpg.Pool, user_id: str) -> list[dict]:
    async with pool.acquire() as conn:
        rows = await conn.fetch(
            "SELECT id, thread_id, goal, status, created_at "
            "FROM analysis_sessions WHERE user_id = $1 ORDER BY created_at DESC",
            user_id,
        )
    return [dict(r) for r in rows]


async def fail_interrupted_sessions(pool: asyncpg.Pool) -> int:
    """Sessions still 'running' at startup belonged to a process that died
    mid-run; without this they would show as running forever."""
    async with pool.acquire() as conn:
        result = await conn.execute(
            """
            UPDATE analysis_sessions
            SET status = 'failed',
                error_message = 'Run was interrupted by a server restart. Please start a new analysis.',
                updated_at = now()
            WHERE status = 'running'
            """
        )
    return int(result.split()[-1])


async def update_status(
    pool: asyncpg.Pool,
    session_id: uuid.UUID,
    status: str,
    error_message: Optional[str] = None,
) -> None:
    async with pool.acquire() as conn:
        await conn.execute(
            """
            UPDATE analysis_sessions
            SET status = $2, error_message = $3, updated_at = now()
            WHERE id = $1
            """,
            session_id,
            status,
            error_message,
        )
