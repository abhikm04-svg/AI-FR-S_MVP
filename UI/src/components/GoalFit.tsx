import type { GoalAssessment } from "../lib/apiClient";
import { assetClassLabel, pct } from "../lib/format";
import { ResultsSection } from "./ResultsSection";

interface GoalFitProps {
  assessment: GoalAssessment;
}

const WEIGHT_LABELS: Record<string, string> = {
  max_drawdown_pct: "Shallow drawdowns",
  sortino_ratio: "Sortino ratio",
  vol_hist_pct: "Low volatility",
  worst_rolling_1y_pct: "Worst 1-year result",
  rolling_1y_positive_pct: "Share of profitable years",
  cagr_pct: "Long-run return (CAGR)",
  sharpe_hist: "Sharpe ratio",
  calmar_ratio: "Calmar ratio",
};

const MIX_CLASSES = ["equity", "debt", "gold"] as const;

function formatYears(years: number): string {
  return `${years} ${years === 1 ? "year" : "years"}`;
}

export function GoalFit({ assessment }: GoalFitProps) {
  const weights = Object.entries(assessment.score_weights).sort(([, a], [, b]) => b - a);
  const mix = MIX_CLASSES.map((cls) => ({
    cls,
    target: assessment.target_mix[cls] ?? 0,
    ideal: assessment.ideal_mix[cls] ?? 0,
  })).filter((row) => row.target > 0 || row.ideal > 0);
  const tightened = assessment.effective_max_volatility_pct < assessment.user_volatility_cap_pct;

  return (
    <ResultsSection
      icon="flag"
      title="Goal fit"
      subtitle={`${assessment.goal_label} · ${formatYears(assessment.horizon_years)} horizon`}
    >
      <div className="grid grid-cols-1 lg:grid-cols-3 gap-6">
        <div>
          <h4 className="text-xs font-semibold uppercase tracking-wider text-on-surface-variant mb-3">
            Target allocation
          </h4>
          <ul className="space-y-3">
            {mix.map(({ cls, target, ideal }) => (
              <li key={cls}>
                <div className="flex justify-between text-sm">
                  <span className="text-on-surface">{assetClassLabel(cls)}</span>
                  <span className="font-mono text-xs text-on-surface-variant">
                    {pct(target, 0)}
                    {target !== ideal && <span title="Ideal mix for this goal"> (ideal {pct(ideal, 0)})</span>}
                  </span>
                </div>
                <div className="mt-1 h-1.5 rounded-full bg-surface-container-high overflow-hidden">
                  <div className="h-full bg-primary" style={{ width: `${Math.min(target, 100)}%` }} />
                </div>
              </li>
            ))}
          </ul>
        </div>

        <div>
          <h4 className="text-xs font-semibold uppercase tracking-wider text-on-surface-variant mb-3">
            Limits applied
          </h4>
          <dl className="space-y-2 text-sm">
            <div className="flex justify-between gap-4">
              <dt className="text-on-surface-variant">Max volatility</dt>
              <dd className="font-mono text-xs text-on-surface">
                {pct(assessment.effective_max_volatility_pct, 0)}
                {tightened && <span className="text-tertiary"> (tightened)</span>}
              </dd>
            </div>
            <div className="flex justify-between gap-4">
              <dt className="text-on-surface-variant">Your risk band</dt>
              <dd className="font-mono text-xs text-on-surface">up to {pct(assessment.user_volatility_cap_pct, 0)}</dd>
            </div>
            <div className="flex justify-between gap-4">
              <dt className="text-on-surface-variant">This goal allows</dt>
              <dd className="font-mono text-xs text-on-surface">up to {pct(assessment.goal_volatility_cap_pct, 0)}</dd>
            </div>
            <div className="flex justify-between gap-4">
              <dt className="text-on-surface-variant">Worst drawdown</dt>
              <dd className="font-mono text-xs text-on-surface">{pct(assessment.max_drawdown_limit_pct, 0)}</dd>
            </div>
            <div className="flex justify-between gap-4">
              <dt className="text-on-surface-variant">Minimum history</dt>
              <dd className="font-mono text-xs text-on-surface">{formatYears(assessment.min_history_years)}</dd>
            </div>
            <div className="flex justify-between gap-4">
              <dt className="text-on-surface-variant">Passed the screen</dt>
              <dd className="font-mono text-xs text-on-surface">
                {assessment.candidates_eligible} of {assessment.candidates_considered}
              </dd>
            </div>
          </dl>
        </div>

        <div>
          <h4 className="text-xs font-semibold uppercase tracking-wider text-on-surface-variant mb-3">
            What the ranking rewards
          </h4>
          <ul className="space-y-1.5 text-sm">
            {weights.map(([key, weight]) => (
              <li key={key} className="flex justify-between gap-4">
                <span className="text-on-surface">{WEIGHT_LABELS[key] ?? key}</span>
                <span className="font-mono text-xs text-on-surface-variant">{pct(weight * 100, 0)}</span>
              </li>
            ))}
          </ul>
        </div>
      </div>

      {assessment.constraints.length > 0 && (
        <ul className="mt-5 space-y-1 text-sm text-on-surface-variant list-disc pl-5">
          {assessment.constraints.map((text) => (
            <li key={text}>{text}</li>
          ))}
        </ul>
      )}

      {assessment.warnings.length > 0 && (
        <ul
          aria-label="Warnings"
          className="mt-4 space-y-2 rounded-lg border border-tertiary/30 bg-tertiary/10 p-4 text-sm text-on-surface"
        >
          {assessment.warnings.map((text) => (
            <li key={text} className="flex gap-2">
              <span className="material-symbols-outlined text-tertiary text-base" aria-hidden="true">
                warning
              </span>
              <span>{text}</span>
            </li>
          ))}
        </ul>
      )}
    </ResultsSection>
  );
}
