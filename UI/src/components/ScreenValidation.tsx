import type { RuleResult, ScreenValidation as ScreenValidationData } from "../lib/apiClient";
import { num, pct, signClass, signedPct } from "../lib/format";
import { ResultsSection } from "./ResultsSection";

interface ScreenValidationProps {
  validation: ScreenValidationData;
}

const MIN_PERIODS_FOR_VERDICT = 3;

function verdict({ periods, goal_rule: goal, sharpe_rule: sharpe }: ScreenValidationData): string {
  if (periods < MIN_PERIODS_FOR_VERDICT) {
    return `Only ${periods} yearly ${periods === 1 ? "step" : "steps"} could be tested, so treat this as anecdotal.`;
  }
  const gap = goal.mean_excess_return_pct - sharpe.mean_excess_return_pct;
  const direction = gap >= 0 ? "beat" : "trailed";
  return `Over ${periods} yearly steps the goal-aware ranking ${direction} the plain Sharpe ranking by ${Math.abs(gap).toFixed(1)} points on average. With so few steps, that gap is suggestive at best.`;
}

function drawdownNote(edge: number): string {
  const direction = edge >= 0 ? "shallower" : "deeper";
  return `The goal-aware top group's worst fall in the following year was ${Math.abs(edge).toFixed(1)} points ${direction} than its asset-class average: this rule exists to protect capital, so this matters as much as the return.`;
}

function RuleRow({ rule }: { rule: RuleResult }) {
  return (
    <tr>
      <th scope="row" className="py-2 pr-4 font-normal text-on-surface">
        {rule.label}
      </th>
      <td className={`py-2 px-4 text-right font-mono text-xs ${signClass(rule.mean_excess_return_pct)}`}>
        {signedPct(rule.mean_excess_return_pct, 2)}
      </td>
      <td className="py-2 px-4 text-right font-mono text-xs">{pct(rule.hit_rate_pct, 0)}</td>
      <td className="py-2 px-4 text-right font-mono text-xs">{num(rule.rank_correlation, 2)}</td>
      <td className={`py-2 pl-4 text-right font-mono text-xs ${signClass(rule.drawdown_edge_pct)}`}>
        {signedPct(rule.drawdown_edge_pct, 1)}
      </td>
    </tr>
  );
}

export function ScreenValidation({ validation }: ScreenValidationProps) {
  return (
    <ResultsSection
      icon="rule"
      title="Does the screen pick winners?"
      subtitle={`Each year the screen ranked ${validation.assets_per_period} assets using only the year before, then the top ${validation.top_group_size} per asset class were followed for the next 12 months.`}
    >
      <div className="overflow-x-auto">
        <table className="w-full text-left border-collapse">
          <thead>
            <tr className="text-xs text-on-surface-variant uppercase tracking-wider border-b border-outline-variant/30">
              <th className="py-2 pr-4 font-semibold">Ranking rule</th>
              <th className="py-2 px-4 font-semibold text-right" title="Average return of the top group minus its asset-class average">
                Excess return
              </th>
              <th className="py-2 px-4 font-semibold text-right" title="Share of years the top group beat its asset-class average">
                Beat average
              </th>
              <th className="py-2 px-4 font-semibold text-right" title="Rank correlation between score and next-year return">
                Rank corr.
              </th>
              <th
                className="py-2 pl-4 font-semibold text-right"
                title="How much shallower the top group's worst fall in the next year was than its asset-class average, in points. Positive means it fell less."
              >
                Fall vs average
              </th>
            </tr>
          </thead>
          <tbody className="text-sm divide-y divide-outline-variant/20">
            <RuleRow rule={validation.goal_rule} />
            <RuleRow rule={validation.sharpe_rule} />
          </tbody>
        </table>
      </div>
      <p className="mt-4 text-sm text-on-surface-variant">{verdict(validation)}</p>
      {validation.goal_rule.drawdown_edge_pct != null && (
        <p className="mt-2 text-sm text-on-surface-variant">{drawdownNote(validation.goal_rule.drawdown_edge_pct)}</p>
      )}
    </ResultsSection>
  );
}
