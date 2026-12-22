"""LangGraph StateGraph wiring (plan.md Section 4). researcher -> analyst ->
backtester -> reporter -> END, with a conditional edge to an error terminal
after the analyst (no asset met the goal's limits) and after the backtester
(no portfolio could be built and tested).
"""
from __future__ import annotations

import asyncpg
from langchain_google_genai import ChatGoogleGenerativeAI
from langgraph.graph import END, StateGraph

from backend.agents.nodes.analyst import analyst_node
from backend.agents.nodes.backtester import backtester_node
from backend.agents.nodes.reporter import reporter_node
from backend.agents.nodes.researcher import researcher_node
from backend.agents.state import AgentState


def _continue_unless_error(next_node: str):
    def route(state: AgentState) -> str:
        return END if state.get("status") == "error" else next_node

    return route


def build_graph(pool: asyncpg.Pool, llm: ChatGoogleGenerativeAI) -> StateGraph:
    graph = StateGraph(AgentState)
    graph.add_node("researcher", researcher_node(pool))
    graph.add_node("analyst", analyst_node)
    graph.add_node("backtester", backtester_node(pool))
    graph.add_node("reporter", reporter_node(llm))

    graph.set_entry_point("researcher")
    graph.add_edge("researcher", "analyst")
    graph.add_conditional_edges(
        "analyst", _continue_unless_error("backtester"), {"backtester": "backtester", END: END}
    )
    graph.add_conditional_edges(
        "backtester", _continue_unless_error("reporter"), {"reporter": "reporter", END: END}
    )
    graph.add_edge("reporter", END)

    return graph
