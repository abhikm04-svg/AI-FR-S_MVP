import type { AssetMetrics } from "../lib/apiClient";
import { num, pct } from "../lib/format";
import { groupByTypeAndClass } from "../lib/groupByCategory";

interface TopRecommendationsProps {
  metrics: AssetMetrics[];
}

const TOP_N = 3;

const ACCENTS = [
  { text: "text-primary", border: "border-primary/20", chip: "text-primary" },
  { text: "text-secondary", border: "border-secondary/20", chip: "text-secondary" },
  { text: "text-tertiary", border: "border-tertiary/20", chip: "text-tertiary" },
] as const;

const CATEGORY_ICONS: Record<string, string> = {
  Stocks: "candlestick_chart",
  "Mutual Funds/ETFs": "pie_chart",
  "Gold/Commodities": "diamond",
};

function categoryIcon(label: string): string {
  const type = label.split(" · ")[0];
  return CATEGORY_ICONS[type] ?? "insights";
}

function rankScore(m: AssetMetrics): number {
  return m.goal_score ?? m.sharpe_ratio;
}

function detail(m: AssetMetrics): string {
  if (m.goal_score == null) {
    return `Sharpe ${num(m.sharpe_ratio)} · ${m.trend} trend · ${pct(m.return_1y_pct)} 1Y return`;
  }
  const parts = [`Goal fit ${m.goal_score.toFixed(0)}/100`];
  if (m.cagr_pct != null) parts.push(`${pct(m.cagr_pct)} CAGR`);
  if (m.max_drawdown_pct != null) parts.push(`${pct(m.max_drawdown_pct)} max drawdown`);
  parts.push(`Sharpe ${num(m.sharpe_hist ?? m.sharpe_ratio)}`);
  return parts.join(" · ");
}

export function TopRecommendations({ metrics }: TopRecommendationsProps) {
  const groups = groupByTypeAndClass(metrics);
  if (groups.length === 0) return null;
  const goalRanked = metrics.some((m) => m.goal_score != null);

  return (
    <div>
      <h3 className="text-lg font-headline font-semibold text-on-surface mt-8 mb-1">Top Recommendations</h3>
      <p className="text-xs text-on-surface-variant mb-4">
        {goalRanked
          ? "Ranked by how well each fits your goal, within its own asset class."
          : "Ranked by risk-adjusted return (Sharpe ratio)."}
      </p>
      <div className="grid grid-cols-1 md:grid-cols-2 xl:grid-cols-3 gap-4">
        {groups.map((group, i) => {
          const accent = ACCENTS[i % ACCENTS.length];
          const top = [...group.items].sort((a, b) => rankScore(b) - rankScore(a)).slice(0, TOP_N);
          return (
            <div className="space-y-3" key={group.key}>
              <h4
                className={`text-sm font-headline font-bold uppercase tracking-wider mb-2 flex items-center gap-2 ${accent.text}`}
              >
                <span className="material-symbols-outlined text-sm">{categoryIcon(group.label)}</span>
                Top {group.label}
              </h4>
              {top.map((m, rank) => (
                <div
                  key={m.ticker}
                  className={`bg-surface-container-low/50 p-4 rounded-lg border backdrop-blur-sm ${accent.border}`}
                >
                  <h5 className="font-bold text-on-surface flex items-baseline gap-2">
                    <span className={`font-mono text-lg ${accent.chip}`}>{rank + 1}.</span>
                    {m.name}
                  </h5>
                  <p className="text-xs text-on-surface-variant mt-1">{detail(m)}</p>
                </div>
              ))}
            </div>
          );
        })}
      </div>
    </div>
  );
}
