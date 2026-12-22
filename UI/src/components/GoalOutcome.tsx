import type { GoalOutcome as GoalOutcomeData } from "../lib/apiClient";
import { fractionPct, inr } from "../lib/format";
import { ResultsSection } from "./ResultsSection";

interface GoalOutcomeProps {
  outcome: GoalOutcomeData;
}

function formatYears(years: number): string {
  return `${years} ${years === 1 ? "year" : "years"}`;
}

export function GoalOutcome({ outcome }: GoalOutcomeProps) {
  const cases = [
    { label: "Poor case", note: "10th percentile", multiple: outcome.p10_multiple, amount: outcome.p10_inr },
    { label: "Typical case", note: "median", multiple: outcome.p50_multiple, amount: outcome.p50_inr },
    { label: "Good case", note: "90th percentile", multiple: outcome.p90_multiple, amount: outcome.p90_inr },
  ];

  return (
    <ResultsSection
      icon="insights"
      title="Will it reach your goal?"
      subtitle={`${outcome.paths.toLocaleString("en-IN")} simulated paths over ${formatYears(outcome.horizon_years)}, resampled from this portfolio's own history`}
    >
      <div className="flex flex-col md:flex-row md:items-end gap-6 mb-6">
        {outcome.probability_of_target != null && (
          <div>
            <p className="font-headline text-4xl font-semibold text-primary">
              {fractionPct(outcome.probability_of_target)}
            </p>
            <p className="text-sm text-on-surface-variant mt-1">chance of reaching {outcome.target_description}</p>
          </div>
        )}
        <div>
          <p className="font-headline text-2xl font-semibold text-on-surface">
            {fractionPct(outcome.probability_of_loss)}
          </p>
          <p className="text-sm text-on-surface-variant mt-1">chance of ending below what you put in</p>
        </div>
      </div>

      <div className="grid grid-cols-1 sm:grid-cols-3 gap-4">
        {cases.map((c) => (
          <div key={c.label} className="rounded-lg border border-outline-variant/40 bg-surface-container/40 p-4">
            <p className="text-xs font-semibold uppercase tracking-wider text-on-surface-variant">
              {c.label} <span className="font-normal normal-case">({c.note})</span>
            </p>
            <p className="mt-2 font-mono text-lg text-on-surface">{c.multiple.toFixed(2)}×</p>
            {c.amount != null && <p className="font-mono text-xs text-on-surface-variant">{inr(c.amount)}</p>}
          </div>
        ))}
      </div>

      {outcome.assumed_return_pct != null &&
        outcome.history_return_pct != null &&
        outcome.assumed_return_pct < outcome.history_return_pct && (
          <p className="mt-4 text-xs text-on-surface-variant">
            The tested years returned {outcome.history_return_pct.toFixed(1)}% a year. That is more than this mix is
            assumed to earn over the long run, so the simulation uses {outcome.assumed_return_pct.toFixed(1)}%.
          </p>
        )}

      {outcome.target_inr != null && outcome.start_value_inr != null && (
        <p className="mt-4 text-xs text-on-surface-variant">
          Starting from {inr(outcome.start_value_inr)}; target {inr(outcome.target_inr)}. Simulated outcomes are not
          forecasts: they reuse past returns, which may not repeat.
        </p>
      )}
    </ResultsSection>
  );
}
