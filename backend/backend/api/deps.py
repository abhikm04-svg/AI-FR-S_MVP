"""FastAPI dependency providers."""
from __future__ import annotations

import re
from typing import Optional

import asyncpg
from fastapi import Header, HTTPException, Query, Request
from langgraph.graph.state import CompiledStateGraph

# Matches the browser-generated UUID; also rejects anything that could be
# mistaken for another user's id or used to bloat the table.
_USER_ID_PATTERN = re.compile(r"^[A-Za-z0-9-]{8,64}$")


def get_pool(request: Request) -> asyncpg.Pool:
    return request.app.state.pool


def get_graph(request: Request) -> CompiledStateGraph:
    return request.app.state.graph


def _validated(user_id: Optional[str]) -> str:
    if not user_id or not _USER_ID_PATTERN.match(user_id):
        raise HTTPException(status_code=400, detail="A valid X-User-Id is required")
    return user_id


def get_user_id(x_user_id: Optional[str] = Header(None)) -> str:
    """Anonymous per-browser UUID, generated client-side and sent as a
    header on every request (no login screen for v1, per plan.md)."""
    return _validated(x_user_id)


def get_stream_user_id(
    x_user_id: Optional[str] = Header(None), user_id: Optional[str] = Query(None)
) -> str:
    """EventSource cannot set request headers, so the progress stream also
    accepts the same anonymous id as a query parameter."""
    return _validated(x_user_id or user_id)
