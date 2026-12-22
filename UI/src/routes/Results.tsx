import { Link, useParams } from "react-router-dom";
import { BacktestSection } from "../components/BacktestSection";
import { ErrorNotice } from "../components/ErrorNotice";
import { GoalFit } from "../components/GoalFit";
import { GoalOutcome } from "../components/GoalOutcome";
import { MetricsTable } from "../components/MetricsTable";
import { PerformanceChart } from "../components/PerformanceChart";
import { RecommendedPortfolio } from "../components/RecommendedPortfolio";
import { RiskReturnScatter } from "../components/RiskReturnScatter";
import { OutOfSample } from "../components/OutOfSample";
import { ScreenValidation } from "../components/ScreenValidation";
import { ThesisReport } from "../components/ThesisReport";
import { TopRecommendations } from "../components/TopRecommendations";
import { usePriceHistory, useSessionDetail } from "../hooks/useSessions";
import { AGENTS } from "../lib/agents";
import { groupByTypeAndClass } from "../lib/groupByCategory";

function relativeTime(isoDate: string): string {
  const diffMs = Date.now() - new Date(isoDate).getTime();
  const minutes = Math.floor(diffMs / 60000);
  if (minutes < 1) return "just now";
  if (minutes < 60) return `${minutes}m ago`;
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return `${hours}h ago`;
  return `${Math.floor(hours / 24)}d ago`;
}

export function Results() {
  const { sessionId } = useParams<{ sessionId: string }>();
  const { data: session, isLoading, isError, error, refetch } = useSessionDetail(sessionId);
  const { data: priceHistory } = usePriceHistory(session?.status === "completed" ? sessionId : undefined);

  if (isLoading) {
    return <p>Loading results…</p>;
  }

  if (isError || !session) {
    return <ErrorNotice title="Couldn't load this report" error={error} onRetry={() => void refetch()} />;
  }

  if (session.status === "failed") {
    return (
      <div role="alert" className="rounded-xl border border-error/30 bg-error-container/40 p-6 text-on-surface">
        <p className="font-headline font-semibold">This analysis didn't finish</p>
        <p className="mt-2 text-sm text-on-surface-variant">
          {session.error_message ?? "The analysis could not be completed."}
        </p>
        <Link to="/" className="inline-block mt-4 text-sm text-primary underline underline-offset-4">
          Adjust your profile and try again
        </Link>
      </div>
    );
  }

  if (session.status !== "completed") {
    return (
      <div className="rounded-xl border border-outline-variant/40 bg-surface-container-low p-6">
        <p className="font-headline font-semibold text-on-surface">This analysis is still running</p>
        <Link to={`/analysis/${session.id}`} className="inline-block mt-3 text-sm text-primary underline underline-offset-4">
          Watch its progress
        </Link>
      </div>
    );
  }

  const metrics = session.analyzed_metrics ?? [];
  const portfolio = session.portfolio ?? [];
  const backtest = session.backtest ?? null;
  const names = Object.fromEntries([...metrics, ...portfolio].map((m) => [m.ticker, m.name]));
  const groups = groupByTypeAndClass(metrics);

  return (
    <div>
      <div className="mb-8 flex flex-col md:flex-row md:items-end justify-between gap-4">
        <div>
          <div className="flex items-center gap-2 mb-2">
            <span className="bg-secondary-container/50 text-on-secondary-container text-xs font-bold px-2 py-1 rounded-full uppercase tracking-wider border border-secondary/20">
              Analysis Complete
            </span>
            <span className="text-on-surface-variant text-sm">
              Generated {relativeTime(session.created_at)}
            </span>
          </div>
          <h1 className="text-3xl font-headline font-semibold text-on-surface tracking-tight">
            Final Investment Report
          </h1>
        </div>
        <div className="flex gap-3">
          <button
            type="button"
            disabled
            title="Not yet supported"
            className="flex items-center gap-2 bg-surface-container-high/50 border border-outline-variant/30 text-on-surface px-4 py-2 rounded-lg text-sm font-medium opacity-50 cursor-not-allowed"
          >
            <span className="material-symbols-outlined text-sm">share</span>
            Share
          </button>
          <button
            type="button"
            disabled
            title="Not yet supported"
            className="flex items-center gap-2 bg-primary/10 border border-primary/30 text-primary px-4 py-2 rounded-lg text-sm font-medium opacity-50 cursor-not-allowed"
          >
            <span className="material-symbols-outlined text-sm">download</span>
            Export PDF
          </button>
        </div>
      </div>

      <article className="bg-surface-container-low rounded-xl shadow-sm border border-outline-variant/40 p-8">
        <h2 className="text-2xl font-headline font-semibold text-primary mb-6 flex items-center gap-2 border-b border-outline-variant/30 pb-4">
          <span className="material-symbols-outlined">psychology</span>
          AI Investment Thesis
        </h2>
        <ThesisReport thesis={session.final_thesis ?? ""} />
        <div className="flex flex-wrap items-center gap-x-5 gap-y-2 mt-8 pt-5 border-t border-outline-variant/20">
          <span className="text-xs text-on-surface-variant uppercase tracking-wider">Sealed by</span>
          {AGENTS.map((agent) => (
            <div key={agent.name} className="flex items-center gap-2" title={agent.role}>
              <span
                className="agent-seal w-7 h-7 text-[0.7rem]"
                style={{ ["--seal" as string]: agent.color }}
                aria-hidden="true"
              >
                <span className="material-symbols-outlined text-sm">{agent.icon}</span>
              </span>
              <span className="text-xs text-on-surface-variant">{agent.name}</span>
            </div>
          ))}
        </div>
      </article>

      <div className="mt-8 space-y-8">
        {session.goal_assessment && <GoalFit assessment={session.goal_assessment} />}
        <RecommendedPortfolio positions={portfolio} />
        {backtest && <BacktestSection backtest={backtest} />}
        {backtest?.goal_outcome && <GoalOutcome outcome={backtest.goal_outcome} />}
        {backtest?.out_of_sample && (
          <OutOfSample result={backtest.out_of_sample} benchmarkLabel={backtest.benchmark_label} />
        )}
        {backtest?.screen_validation && <ScreenValidation validation={backtest.screen_validation} />}
      </div>

      <div className="mt-8">
        <TopRecommendations metrics={metrics} />
      </div>

      <div className="grid grid-cols-1 md:grid-cols-2 gap-6 mt-8">
        <PerformanceChart
          series={priceHistory ?? {}}
          names={names}
          title={portfolio.length > 0 ? "Largest holdings (normalized)" : undefined}
        />
        <RiskReturnScatter metrics={metrics} />
      </div>

      <div className="mt-8 space-y-8">
        {groups.map((group) => (
          <section
            key={group.key}
            className="bg-surface-container-low rounded-xl shadow-sm border border-outline-variant/40 overflow-hidden"
          >
            <div className="p-6 border-b border-outline-variant/30 bg-surface-container-low/30">
              <h3 className="font-headline font-semibold text-on-surface">{group.label}</h3>
              <p className="text-xs text-on-surface-variant">Top selected {group.items.length}</p>
            </div>
            <MetricsTable metrics={group.items} />
          </section>
        ))}
      </div>
    </div>
  );
}
