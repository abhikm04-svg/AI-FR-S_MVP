import { Fragment, useEffect } from "react";
import { Link, useNavigate, useParams } from "react-router-dom";
import { AgentProgressCard } from "../components/AgentProgressCard";
import { useAnalysisStream } from "../hooks/useAnalysisStream";
import { deriveCardStates } from "../lib/agentStates";
import { AGENTS } from "../lib/agents";

export function AnalysisRun() {
  const { sessionId } = useParams<{ sessionId: string }>();
  const navigate = useNavigate();
  const stream = useAnalysisStream(sessionId);

  const sessionStatus = stream?.sessionStatus ?? "pending";
  const cards = deriveCardStates(stream?.nodeStatus ?? null, sessionStatus, stream?.failedStep);
  const working = AGENTS.find((agent) => cards[agent.step] === "active");

  useEffect(() => {
    if (sessionStatus === "completed" && sessionId) {
      navigate(`/results/${sessionId}`);
    }
  }, [sessionStatus, sessionId, navigate]);

  return (
    <div className="w-full">
      <h1 className="text-3xl font-headline font-semibold text-on-surface tracking-tight mb-1 text-center">
        Agent Workflow: Analysis
      </h1>
      <p className="text-on-surface-variant text-sm mb-10 text-center max-w-2xl mx-auto">
        Our AI agents are currently processing your request. Please hold while we compile the
        necessary data and formulate the investment thesis.
      </p>
      <p className="sr-only" aria-live="polite">
        {working ? `${working.name}, the ${working.role}, is working.` : ""}
      </p>

      <div className="flex flex-col lg:flex-row lg:items-stretch gap-0 lg:gap-4">
        {AGENTS.map((agent, i) => (
          <Fragment key={agent.step}>
            {i > 0 && (
              <>
                <div className="stepper-connector lg:hidden" />
                <div
                  aria-hidden="true"
                  className="hidden lg:flex items-center justify-center text-on-surface-variant/40 material-symbols-outlined"
                >
                  arrow_forward
                </div>
              </>
            )}
            <div className="flex-1">
              <AgentProgressCard
                icon={agent.icon}
                name={agent.name}
                role={agent.role}
                description={agent.description}
                variant={agent.step}
                state={cards[agent.step]}
              />
            </div>
          </Fragment>
        ))}
      </div>

      {sessionStatus === "failed" && (
        <div role="alert" className="text-center mt-5">
          <p className="text-error text-sm">
            {stream?.errorMessage ?? "The analysis could not be completed."}
          </p>
          <Link to="/" className="inline-block mt-3 text-sm text-primary underline underline-offset-4">
            Adjust your profile and try again
          </Link>
        </div>
      )}

      <div className="flex justify-center mt-6">
        <button
          type="button"
          disabled
          title="Not yet supported"
          className="px-5 py-2 rounded-xl border border-outline-variant text-on-surface-variant text-sm opacity-50 cursor-not-allowed"
        >
          Cancel Analysis
        </button>
      </div>
    </div>
  );
}
