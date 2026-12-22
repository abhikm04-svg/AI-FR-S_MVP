import type { AgentStep } from "./agentStates";

export interface AgentInfo {
  step: AgentStep;
  icon: string;
  name: string;
  role: string;
  description: string;
  color: string;
}

/** The four agents in pipeline order; shared by the progress and results pages. */
export const AGENTS: readonly AgentInfo[] = [
  {
    step: "researcher",
    icon: "travel_explore",
    name: "Chanakya",
    role: "Market Researcher",
    description: "Scanning NSE/BSE markets for stocks, ETFs, and mutual funds…",
    color: "var(--color-primary)",
  },
  {
    step: "analyst",
    icon: "calculate",
    name: "Aryabhata",
    role: "Financial Analyst",
    description: "Screening candidates against your goal, horizon and risk limits…",
    color: "var(--color-secondary)",
  },
  {
    step: "backtester",
    icon: "query_stats",
    name: "Ramanujan",
    role: "Backtest Analyst",
    description: "Building the portfolio and testing it against five years of history…",
    color: "var(--color-quaternary)",
  },
  {
    step: "reporter",
    icon: "description",
    name: "Tagore",
    role: "Business Analyst",
    description: "Drafting the investment thesis…",
    color: "var(--color-tertiary)",
  },
];
