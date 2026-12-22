import { useMemo } from "react";
import type { BacktestSummary, PortfolioStats, PricePoint } from "../lib/apiClient";
import { fractionPct, num, pct, signClass, signedPct } from "../lib/format";
import { PerformanceChart } from "./PerformanceChart";
import { ResultsSection } from "./ResultsSection";

interface BacktestSectionProps {
  backtest: BacktestSummary;
}

const STAT_ROWS: Array<{ label: string; value: (s: PortfolioStats) => string }> = [
  { label: "Total return", value: (s) => signedPct(s.total_return_pct) },
  { label: "CAGR", value: (s) => pct(s.cagr_pct) },
  { label: "Volatility", value: (s) => pct(s.volatility_pct) },
  { label: "Sharpe ratio", value: (s) => num(s.sharpe_ratio) },
  { label: "Sortino ratio", value: (s) => num(s.sortino_ratio) },
  { label: "Calmar ratio", value: (s) => num(s.calmar_ratio) },
  { label: "Max drawdown", value: (s) => pct(s.max_drawdown_pct) },
  { label: "Longest time under water", value: (s) => `${s.max_drawdown_days} days` },
  { label: "Daily VaR (95%)", value: (s) => pct(s.var_95_pct, 2) },
  { label: "Daily CVaR (95%)", value: (s) => pct(s.cvar_95_pct, 2) },
];

function curveSeries(backtest: BacktestSummary): Record<string, PricePoint[]> {
  const portfolio: PricePoint[] = backtest.curve.map((p) => ({ date: p.date, value: p.portfolio }));
  const benchmark: PricePoint[] = backtest.curve.flatMap((p) =>
    p.benchmark == null ? [] : [{ date: p.date, value: p.benchmark }],
  );
  return benchmark.length > 0 ? { portfolio, benchmark } : { portfolio };
}

export function BacktestSection({ backtest }: BacktestSectionProps) {
  const series = useMemo(() => curveSeries(backtest), [backtest]);
  const names = { portfolio: "Recommended portfolio", benchmark: backtest.benchmark_label };
  const { relative, benchmark, calendar_years: years } = backtest;

  return (
    <div className="space-y-6">
      <PerformanceChart
        series={series}
        names={names}
        title="Backtest: portfolio vs benchmark"
        description={`Growth of ₹100 from ${backtest.start} to ${backtest.end}, rebalanced ${backtest.rebalance}, against ${backtest.benchmark_label}.`}
      />

      <ResultsSection
        icon="query_stats"
        title="Backtest results"
        subtitle={`${backtest.years.toFixed(1)} years of history, ${backtest.start} to ${backtest.end}`}
      >
        <div className="grid grid-cols-1 lg:grid-cols-2 gap-8">
          <div className="overflow-x-auto">
            <table className="w-full text-left border-collapse">
              <thead>
                <tr className="text-xs text-on-surface-variant uppercase tracking-wider border-b border-outline-variant/30">
                  <th className="py-2 pr-4 font-semibold">Measure</th>
                  <th className="py-2 px-4 font-semibold text-right">Portfolio</th>
                  {benchmark && <th className="py-2 pl-4 font-semibold text-right">Benchmark</th>}
                </tr>
              </thead>
              <tbody className="text-sm text-on-surface divide-y divide-outline-variant/20">
                {STAT_ROWS.map((row) => (
                  <tr key={row.label}>
                    <th scope="row" className="py-2 pr-4 font-normal text-on-surface-variant">
                      {row.label}
                    </th>
                    <td className="py-2 px-4 text-right font-mono text-xs">{row.value(backtest.portfolio)}</td>
                    {benchmark && (
                      <td className="py-2 pl-4 text-right font-mono text-xs text-on-surface-variant">
                        {row.value(benchmark)}
                      </td>
                    )}
                  </tr>
                ))}
              </tbody>
            </table>
          </div>

          <div className="space-y-6">
            {relative && (
              <div>
                <h4 className="text-xs font-semibold uppercase tracking-wider text-on-surface-variant mb-3">
                  Against the benchmark
                </h4>
                <dl className="grid grid-cols-2 gap-x-6 gap-y-2 text-sm">
                  <dt className="text-on-surface-variant">Alpha (per year)</dt>
                  <dd className={`text-right font-mono text-xs ${signClass(relative.alpha_pct)}`}>
                    {signedPct(relative.alpha_pct)}
                  </dd>
                  <dt className="text-on-surface-variant">Beta</dt>
                  <dd className="text-right font-mono text-xs">{num(relative.beta)}</dd>
                  <dt className="text-on-surface-variant">Tracking error</dt>
                  <dd className="text-right font-mono text-xs">{pct(relative.tracking_error_pct)}</dd>
                  <dt className="text-on-surface-variant">Information ratio</dt>
                  <dd className="text-right font-mono text-xs">{num(relative.information_ratio)}</dd>
                  <dt className="text-on-surface-variant">Up-market capture</dt>
                  <dd className="text-right font-mono text-xs">{fractionPct(relative.up_capture)}</dd>
                  <dt className="text-on-surface-variant">Down-market capture</dt>
                  <dd className="text-right font-mono text-xs">{fractionPct(relative.down_capture)}</dd>
                  <dt className="text-on-surface-variant">Correlation</dt>
                  <dd className="text-right font-mono text-xs">{num(relative.correlation)}</dd>
                </dl>
              </div>
            )}

            {years.length > 0 && (
              <div>
                <h4 className="text-xs font-semibold uppercase tracking-wider text-on-surface-variant mb-3">
                  Calendar-year returns
                </h4>
                <table className="w-full text-left border-collapse text-sm">
                  <thead>
                    <tr className="text-xs text-on-surface-variant border-b border-outline-variant/30">
                      <th className="py-1 pr-4 font-semibold">Year</th>
                      <th className="py-1 px-4 font-semibold text-right">Portfolio</th>
                      {benchmark && <th className="py-1 pl-4 font-semibold text-right">Benchmark</th>}
                    </tr>
                  </thead>
                  <tbody className="divide-y divide-outline-variant/20">
                    {years.map((row, i) => (
                      <tr key={row.year}>
                        <th scope="row" className="py-1.5 pr-4 font-normal text-on-surface-variant">
                          {row.year}
                          {(i === 0 || i === years.length - 1) && "*"}
                        </th>
                        <td className={`py-1.5 px-4 text-right font-mono text-xs ${signClass(row.portfolio_pct)}`}>
                          {signedPct(row.portfolio_pct)}
                        </td>
                        {benchmark && (
                          <td className={`py-1.5 pl-4 text-right font-mono text-xs ${signClass(row.benchmark_pct)}`}>
                            {signedPct(row.benchmark_pct)}
                          </td>
                        )}
                      </tr>
                    ))}
                  </tbody>
                </table>
                <p className="mt-2 text-xs text-on-surface-variant">
                  * The first and last years may cover only part of the year.
                </p>
              </div>
            )}
          </div>
        </div>

        {backtest.portfolio_notes.length > 0 && (
          <ul className="mt-6 space-y-1 text-sm text-on-surface-variant list-disc pl-5">
            {backtest.portfolio_notes.map((note) => (
              <li key={note}>{note}</li>
            ))}
          </ul>
        )}

        {backtest.limitations.length > 0 && (
          <div className="mt-6 rounded-lg border border-outline-variant/40 bg-surface-container/40 p-4">
            <h4 className="text-xs font-semibold uppercase tracking-wider text-on-surface-variant mb-2">
              What this backtest cannot tell you
            </h4>
            <ul className="space-y-1 text-sm text-on-surface-variant list-disc pl-5">
              {backtest.limitations.map((text) => (
                <li key={text}>{text}</li>
              ))}
            </ul>
          </div>
        )}
      </ResultsSection>
    </div>
  );
}
