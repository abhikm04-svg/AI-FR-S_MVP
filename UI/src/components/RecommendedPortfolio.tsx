import type { PortfolioPosition } from "../lib/apiClient";
import { assetClassLabel, inr, pct } from "../lib/format";
import { ResultsSection } from "./ResultsSection";

interface RecommendedPortfolioProps {
  positions: PortfolioPosition[];
}

const CLASS_COLORS: Record<string, string> = {
  equity: "var(--color-primary)",
  debt: "var(--color-secondary)",
  gold: "var(--color-tertiary)",
};

function weightByClass(positions: PortfolioPosition[]): Array<[string, number]> {
  const totals = new Map<string, number>();
  for (const p of positions) totals.set(p.asset_class, (totals.get(p.asset_class) ?? 0) + p.weight_pct);
  return Array.from(totals.entries()).sort(([, a], [, b]) => b - a);
}

export function RecommendedPortfolio({ positions }: RecommendedPortfolioProps) {
  if (positions.length === 0) return null;

  const sorted = [...positions].sort((a, b) => b.weight_pct - a.weight_pct);
  const classes = weightByClass(positions);
  const hasAmounts = positions.some((p) => p.amount_inr != null);
  const totalAmount = positions.reduce((sum, p) => sum + (p.amount_inr ?? 0), 0);

  return (
    <ResultsSection
      icon="account_balance"
      title="Recommended portfolio"
      subtitle="Weights are set by the goal's allocation target, capped per holding, and sized by volatility."
    >
      <div
        role="img"
        aria-label={`Allocation: ${classes.map(([cls, w]) => `${assetClassLabel(cls)} ${pct(w, 0)}`).join(", ")}`}
        className="flex h-3 overflow-hidden rounded-full bg-surface-container-high"
      >
        {classes.map(([cls, weight]) => (
          <div
            key={cls}
            style={{ width: `${weight}%`, background: CLASS_COLORS[cls] ?? "var(--color-outline)" }}
          />
        ))}
      </div>
      <ul className="mt-2 mb-5 flex flex-wrap gap-x-5 gap-y-1 text-xs text-on-surface-variant">
        {classes.map(([cls, weight]) => (
          <li key={cls} className="flex items-center gap-1.5">
            <span
              className="inline-block h-2 w-2 rounded-full"
              style={{ background: CLASS_COLORS[cls] ?? "var(--color-outline)" }}
              aria-hidden="true"
            />
            {assetClassLabel(cls)} {pct(weight, 0)}
          </li>
        ))}
      </ul>

      <div className="overflow-x-auto">
        <table className="w-full text-left border-collapse">
          <thead>
            <tr className="text-xs text-on-surface-variant uppercase tracking-wider border-b border-outline-variant/30">
              <th className="py-2 pr-4 font-semibold">Holding</th>
              <th className="py-2 px-4 font-semibold">Class</th>
              <th className="py-2 px-4 font-semibold text-right">Weight</th>
              {hasAmounts && <th className="py-2 px-4 font-semibold text-right">Amount</th>}
              <th className="py-2 pl-4 font-semibold text-right">Goal fit</th>
            </tr>
          </thead>
          <tbody className="text-sm text-on-surface divide-y divide-outline-variant/20">
            {sorted.map((p) => (
              <tr key={p.ticker}>
                <td className="py-3 pr-4">
                  <div className="font-medium">{p.name}</div>
                  <div className="font-mono text-xs text-on-surface-variant">{p.ticker}</div>
                </td>
                <td className="py-3 px-4 text-on-surface-variant">{assetClassLabel(p.asset_class)}</td>
                <td className="py-3 px-4 text-right font-mono text-xs">{pct(p.weight_pct)}</td>
                {hasAmounts && <td className="py-3 px-4 text-right font-mono text-xs">{inr(p.amount_inr)}</td>}
                <td className="py-3 pl-4 text-right font-mono text-xs text-primary">
                  {p.goal_score == null ? "—" : p.goal_score.toFixed(0)}
                </td>
              </tr>
            ))}
          </tbody>
          {hasAmounts && (
            <tfoot>
              <tr className="border-t border-outline-variant/30 text-sm font-semibold text-on-surface">
                <td className="py-3 pr-4" colSpan={3}>
                  Total
                </td>
                <td className="py-3 px-4 text-right font-mono text-xs">{inr(totalAmount)}</td>
                <td />
              </tr>
            </tfoot>
          )}
        </table>
      </div>
    </ResultsSection>
  );
}
