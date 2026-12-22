export type CardState = "pending" | "active" | "done" | "error";

export type AgentStep = "researcher" | "analyst" | "backtester" | "reporter";

export type AgentCardStates = Record<AgentStep, CardState>;

const AGENT_STEPS: readonly AgentStep[] = ["researcher", "analyst", "backtester", "reporter"];

/** The graph's node status names the step that is running now (each node
 * leaves the status of the step that follows it). */
const ACTIVE_STEP: Record<string, AgentStep> = {
  researching: "researcher",
  analyzing: "analyst",
  backtesting: "backtester",
  reporting: "reporter",
};

function allAt(state: CardState): AgentCardStates {
  return { researcher: state, analyst: state, backtester: state, reporter: state };
}

/** Steps before `index` are done, the one at `index` is in `current`, the rest haven't run. */
function progressTo(index: number, current: CardState): AgentCardStates {
  const states = allAt("pending");
  AGENT_STEPS.forEach((step, i) => {
    if (i < index) states[step] = "done";
    else if (i === index) states[step] = current;
  });
  return states;
}

/** Maps the graph's node status onto the four agent progress cards. For a
 * failed run, `failedStep` (sent by the stream) says which card to flag. */
export function deriveCardStates(
  nodeStatus: string | null,
  sessionStatus: string,
  failedStep?: string | null,
): AgentCardStates {
  if (sessionStatus === "pending") return allAt("pending");
  if (sessionStatus === "completed" || nodeStatus === "done") return allAt("done");

  if (sessionStatus === "failed" || nodeStatus === "error") {
    const failedAt = AGENT_STEPS.indexOf(failedStep as AgentStep);
    return failedAt === -1 ? allAt("pending") : progressTo(failedAt, "error");
  }

  // Running, but the graph hasn't reported a node status yet: still on the first step.
  return progressTo(AGENT_STEPS.indexOf(ACTIVE_STEP[nodeStatus ?? ""] ?? "researcher"), "active");
}
