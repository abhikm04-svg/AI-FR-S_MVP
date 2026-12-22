"""asyncpg connection pool factory -- the direct Postgres connection used by
the ingestion pipeline, repositories, and the LangGraph checkpointer.
"""
from __future__ import annotations

import asyncpg

DEFAULT_POOL_MAX_SIZE = 25


async def create_pool(
    dsn: str, min_size: int = 1, max_size: int = DEFAULT_POOL_MAX_SIZE
) -> asyncpg.Pool:
    return await asyncpg.create_pool(dsn, min_size=min_size, max_size=max_size)
