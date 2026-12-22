import type { OutOfSampleResult, PortfolioStats } from "../lib/apiClient";
import { pct } from "../lib/format";
import { ResultsSection } from "./ResultsSection";

interface OutOfSampleProps {
  result: OutOfSampleResult;
  benchmarkLabel: string;
}

const MIN_PERIODS_FOR_VERDICT = 3;

const ROWS: Array<{ label: string; value: (s: PortfolioStats) => string }> = [
  { label: "CAGR", value: (s) => pct(s.cagr_pct) },
  { label: "Volatility", value: (s) => pct(s.volatility_pct) },
  { label: "Max drawdown", value: (s) => pct(s.max_drawdown_pct) },
  { label: "Total return", value: (s) => pct(s.total_return_pct) },
];

function verdict({ periods, benchmark, periods_beating_benchmark: beat }: OutOfSampleResult): string {
  if (!benchmark) return `${periods} yearly steps were tested; there was no benchmark to compare them with.`;
  const counted = `beat its benchmark in ${beat} of ${periods} years`;
  if (periods < MIN_PERIODS_FOR_VERDICT) {
    return `Only ${periods} yearly steps could be tested (it ${counted}), so treat this as anecdotal.`;
  }
  return `The rule ${counted}. With so few years, that is suggestive at best, and funds that closed or merged are missing, so it is still flattered.`;
}

export function OutOfSample({ result, benchmarkLabel }: OutOfSampleProps) {
  const { benchmark } = result;
  return (
    <ResultsSection
      icon="science"
      title="Would this rule have worked? (out of sample)"
      subtitle={`Each year from ${result.start} to ${result.end} the whole rule (screen, goal score, shortlist and weights) was run on only the history known that day, and the portfolio it chose was held for 12 months. Benchmark: ${benchmarkLabel}.`}
    >
      <div className="overflow-x-auto">
        <table className="w-full text-left border-collapse">
          <thead>
            <tr className="text-xs text-on-surface-variant uppercase tracking-wider border-b border-outline-variant/30">
              <th className="py-2 pr-4 font-semibold">Measure</th>
              <th className="py-2 px-4 font-semibold text-right">Rule, chained</th>
              {benchmark && <th className="py-2 pl-4 font-semibold text-right">Benchmark</th>}
            </tr>
          </thead>
          <tbody className="text-sm text-on-surface divide-y divide-outline-variant/20">
            {ROWS.map((row) => (
              <tr key={row.label}>
                <th scope="row" className="py-2 pr-4 font-normal text-on-surface-variant">
                  {row.label}
                </th>
                <td className="py-2 px-4 text-right font-mono text-xs">{row.value(result.portfolio)}</td>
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
      <p className="mt-4 text-sm text-on-surface-variant">{verdict(result)}</p>
    </ResultsSection>
  );
}
