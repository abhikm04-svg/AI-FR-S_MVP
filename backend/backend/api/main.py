"""FastAPI app factory. Wires up the DB pool, LangGraph checkpointer, and
LLM client at startup; compiles the graph once and reuses it across requests.
"""
from __future__ import annotations

import asyncio
import logging
import sys
from contextlib import asynccontextmanager

if sys.platform == "win32":
    # psycopg's async mode (used by the LangGraph Postgres checkpointer)
    # can't run on Windows' default ProactorEventLoop.
    asyncio.set_event_loop_policy(asyncio.WindowsSelectorEventLoopPolicy())

from fastapi import FastAPI
from fastapi.middleware.cors import CORSMiddleware
from langchain_google_genai import ChatGoogleGenerativeAI
from langgraph.checkpoint.postgres.aio import AsyncPostgresSaver
from langgraph.checkpoint.serde.jsonplus import JsonPlusSerializer

from backend.agents.graph import build_graph
from backend.api.routes import health, sessions
from backend.core.config import get_settings
from backend.core.log_setup import configure_logging
from backend.db.apply_migrations import apply_migrations
from backend.db.connection import create_pool
from backend.ingestion.scheduler import ingestion_loop
from backend.repository import sessions as sessions_repo

log = logging.getLogger(__name__)

# AgentState holds Pydantic models directly -- explicitly allow them through
# the checkpointer's msgpack serializer so a future LangGraph version doesn't
# start blocking them (see the "Deserializing unregistered type" deprecation
# warning).
_ALLOWED_MSGPACK_MODULES = [
    ("backend.data.models", name)
    for name in (
        "UserPrefs",
        "AssetRef",
        "AssetMetrics",
        "GoalAssessment",
        "PortfolioPosition",
        "PortfolioStats",
        "RelativeStats",
        "CurvePoint",
        "YearReturn",
        "GoalOutcome",
        "RuleResult",
        "ScreenValidation",
        "OutOfSampleResult",
        "BacktestSummary",
    )
]


@asynccontextmanager
async def lifespan(app: FastAPI):
    settings = get_settings()
    await apply_migrations(settings.database_url)
    pool = await create_pool(settings.database_url)
    app.state.background_tasks = set()
    app.state.run_start_lock = asyncio.Lock()

    interrupted = await sessions_repo.fail_interrupted_sessions(pool)
    if interrupted:
        log.warning("marked %d session(s) interrupted by a restart as failed", interrupted)

    serde = JsonPlusSerializer(allowed_msgpack_modules=_ALLOWED_MSGPACK_MODULES)
    async with AsyncPostgresSaver.from_conn_string(settings.database_url, serde=serde) as saver:
        await saver.setup()

        llm = ChatGoogleGenerativeAI(model=settings.gemini_model, google_api_key=settings.gemini_api_key)
        graph = build_graph(pool, llm).compile(checkpointer=saver)

        app.state.pool = pool
        app.state.graph = graph

        ingestion_task = asyncio.create_task(ingestion_loop(pool))
        try:
            yield
        finally:
            ingestion_task.cancel()
            await asyncio.gather(ingestion_task, return_exceptions=True)

    await pool.close()


def create_app() -> FastAPI:
    configure_logging()
    settings = get_settings()
    app = FastAPI(title="FinAgents India API", lifespan=lifespan)
    app.add_middleware(
        CORSMiddleware,
        allow_origins=settings.cors_origins,
        allow_methods=["GET", "POST"],
        allow_headers=["Content-Type", "X-User-Id"],
    )
    app.include_router(health.router)
    app.include_router(sessions.router, prefix="/api")
    return app


app = create_app()
