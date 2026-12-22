import { type FormEvent, useState } from "react";
import { useNavigate } from "react-router-dom";
import { useCreateSession } from "../hooks/useSessions";
import {
  CAPITAL_MAX_INR,
  GOAL_OPTIONS,
  HORIZON_YEARS_MAX,
  HORIZON_YEARS_MIN,
  INSTRUMENT_OPTIONS,
  RETURN_OPTIONS,
  RISK_OPTIONS,
  TARGET_AMOUNT_MAX_INR,
} from "../lib/formOptions";

const inputClass =
  "block w-full mt-1.5 px-3 py-2 border border-outline-variant rounded-md bg-surface-container-high text-on-surface text-sm focus:outline-none focus:border-primary";

/** Optional rupee amount: empty is fine, otherwise it must be a positive number within the API's limit. */
function optionalAmountError(raw: string, max: number): string | null {
  if (raw.trim() === "") return null;
  const value = Number(raw);
  if (!Number.isFinite(value) || value <= 0) return "Enter an amount greater than zero, or leave it blank.";
  if (value > max) return `Amount is too large (maximum ₹${max.toLocaleString("en-IN")}).`;
  return null;
}

function FieldError({ id, message }: { id: string; message: string | null }) {
  if (!message) return null;
  return (
    <p id={id} role="alert" className="text-error text-xs mt-1">
      {message}
    </p>
  );
}

export function ProfileSetup() {
  const navigate = useNavigate();
  const createSession = useCreateSession();

  const [instruments, setInstruments] = useState<string[]>(["Stocks", "Mutual Funds/ETFs"]);
  const [allowRange, setAllowRange] = useState(false);
  const [riskSingle, setRiskSingle] = useState<string>(RISK_OPTIONS[2]); // "Moderate"
  const [riskStart, setRiskStart] = useState<string>(RISK_OPTIONS[1]); // "Conservative"
  const [riskEnd, setRiskEnd] = useState<string>(RISK_OPTIONS[2]); // "Moderate"
  const [targetReturn, setTargetReturn] = useState("12");
  const [goalType, setGoalType] = useState<string>("wealth_creation");
  const [horizon, setHorizon] = useState("10");
  const [capital, setCapital] = useState("");
  const [targetAmount, setTargetAmount] = useState("");

  const horizonYears = Number(horizon);
  const horizonError =
    horizon.trim() === "" ||
    !Number.isFinite(horizonYears) ||
    horizonYears < HORIZON_YEARS_MIN ||
    horizonYears > HORIZON_YEARS_MAX
      ? `Enter a horizon between ${HORIZON_YEARS_MIN} and ${HORIZON_YEARS_MAX} years.`
      : null;
  const capitalError = optionalAmountError(capital, CAPITAL_MAX_INR);
  const targetAmountError = optionalAmountError(targetAmount, TARGET_AMOUNT_MAX_INR);
  const riskOrder: readonly string[] = RISK_OPTIONS;
  const rangeError =
    allowRange && riskOrder.indexOf(riskStart) > riskOrder.indexOf(riskEnd)
      ? "The range must run from the lower risk level to the higher one."
      : null;
  const noInstruments = instruments.length === 0;
  const invalid = noInstruments || !!(horizonError || capitalError || targetAmountError || rangeError);
  const selectedGoal = GOAL_OPTIONS.find((g) => g.value === goalType);

  function toggleInstrument(name: string) {
    setInstruments((prev) => (prev.includes(name) ? prev.filter((i) => i !== name) : [...prev, name]));
  }

  async function handleSubmit(event: FormEvent) {
    event.preventDefault();
    if (invalid) return;

    try {
      const session = await createSession.mutateAsync({
        instruments,
        risk: allowRange ? [riskStart, riskEnd] : riskSingle,
        target_return: targetReturn,
        goal_type: goalType,
        horizon_years: horizonYears,
        capital: capital.trim() ? Number(capital) : undefined,
        target_amount: targetAmount.trim() ? Number(targetAmount) : undefined,
      });
      navigate(`/analysis/${session.id}`);
    } catch {
      // The mutation's error state renders the message below the button.
    }
  }

  return (
    <div className="w-full">
      <h1 className="text-2xl sm:text-3xl font-headline font-semibold text-on-surface tracking-tight mb-1">
        Investor Profile Setup
      </h1>
      <p className="text-on-surface-variant text-sm mb-6 sm:mb-8">
        Configure your parameters to initialize the AI analyst agents.
      </p>
      <form
        onSubmit={handleSubmit}
        className="bg-surface-container-low rounded-xl shadow-sm border border-outline-variant/40 p-5 sm:p-8 lg:p-10"
      >
        <div className="grid grid-cols-1 lg:grid-cols-2 gap-x-12 gap-y-8">
          <fieldset className="border-none p-0 m-0">
            <legend className="font-headline font-semibold text-on-surface mb-2">
              Investment Preference
            </legend>
            <div className="flex flex-wrap gap-2">
              {INSTRUMENT_OPTIONS.map((option) => {
                const selected = instruments.includes(option);
                return (
                  <button
                    key={option}
                    type="button"
                    aria-pressed={selected}
                    onClick={() => toggleInstrument(option)}
                    className={`rounded-full px-4 py-2 text-sm border transition-colors ${
                      selected
                        ? "bg-primary/10 text-primary border-primary/40 font-semibold"
                        : "text-on-surface-variant border-outline-variant hover:bg-surface-container-high"
                    }`}
                  >
                    {option}
                  </button>
                );
              })}
            </div>
            {noInstruments && (
              <p role="alert" className="text-error text-sm mt-2">
                Select at least one investment type.
              </p>
            )}

            <div className="mt-8">
              <span className="font-headline font-semibold text-on-surface mb-2 block">
                Risk Appetite
              </span>
              <label className="flex items-center gap-2 text-sm text-on-surface-variant mb-3">
                <input
                  type="checkbox"
                  checked={allowRange}
                  onChange={(e) => setAllowRange(e.target.checked)}
                />
                Allow Range Selection
              </label>
              {allowRange ? (
                <div>
                  <div className="flex flex-col sm:flex-row gap-4">
                    <label className="text-sm text-on-surface-variant flex-1">
                      From
                      <select
                        className={inputClass}
                        value={riskStart}
                        onChange={(e) => setRiskStart(e.target.value)}
                      >
                        {RISK_OPTIONS.map((r) => (
                          <option key={r} value={r}>
                            {r}
                          </option>
                        ))}
                      </select>
                    </label>
                    <label className="text-sm text-on-surface-variant flex-1">
                      To
                      <select
                        className={inputClass}
                        value={riskEnd}
                        onChange={(e) => setRiskEnd(e.target.value)}
                      >
                        {RISK_OPTIONS.map((r) => (
                          <option key={r} value={r}>
                            {r}
                          </option>
                        ))}
                      </select>
                    </label>
                  </div>
                  <FieldError id="risk-range-error" message={rangeError} />
                </div>
              ) : (
                <div className="segmented" role="radiogroup" aria-label="Risk Appetite">
                  {RISK_OPTIONS.map((r) => (
                    <button
                      key={r}
                      type="button"
                      role="radio"
                      aria-checked={riskSingle === r}
                      className={riskSingle === r ? "selected" : undefined}
                      onClick={() => setRiskSingle(r)}
                    >
                      {r}
                    </button>
                  ))}
                </div>
              )}
            </div>
          </fieldset>

          <div className="flex flex-col">
            <div className="flex flex-col sm:flex-row gap-4">
              <label className="text-sm text-on-surface-variant flex-1">
                Target Return (CAGR %)
                <select
                  className={inputClass}
                  value={targetReturn}
                  onChange={(e) => setTargetReturn(e.target.value)}
                >
                  {RETURN_OPTIONS.map((r) => (
                    <option key={r} value={r}>
                      {r}
                    </option>
                  ))}
                </select>
              </label>
              <div className="text-sm text-on-surface-variant flex-1">
                <label>
                  Time Horizon (years)
                  <input
                    type="number"
                    inputMode="decimal"
                    step="any"
                    min={HORIZON_YEARS_MIN}
                    max={HORIZON_YEARS_MAX}
                    className={inputClass}
                    value={horizon}
                    onChange={(e) => setHorizon(e.target.value)}
                    aria-invalid={!!horizonError}
                    aria-describedby={horizonError ? "horizon-error" : undefined}
                  />
                </label>
                <FieldError id="horizon-error" message={horizonError} />
              </div>
            </div>

            <label className="block text-sm text-on-surface-variant mt-6">
              Financial Goal
              <select className={inputClass} value={goalType} onChange={(e) => setGoalType(e.target.value)}>
                {GOAL_OPTIONS.map((g) => (
                  <option key={g.value} value={g.value}>
                    {g.label}
                  </option>
                ))}
              </select>
            </label>
            {selectedGoal && <p className="text-xs text-on-surface-variant mt-1.5">{selectedGoal.hint}</p>}

            <div className="mt-6">
              <label className="block text-sm text-on-surface-variant">
                Capital to Deploy (₹, optional)
                <div className="relative mt-1.5">
                  <span className="absolute left-3 top-1/2 -translate-y-1/2 text-on-surface-variant text-sm">
                    ₹
                  </span>
                  <input
                    type="number"
                    min={0}
                    value={capital}
                    onChange={(e) => setCapital(e.target.value)}
                    aria-invalid={!!capitalError}
                    aria-describedby={capitalError ? "capital-error" : undefined}
                    className="block w-full pl-8 pr-12 py-2 border border-outline-variant rounded-lg bg-surface-container-high text-on-surface text-sm focus:outline-none focus:border-primary"
                  />
                  <span className="absolute right-3 top-1/2 -translate-y-1/2 text-on-surface-variant text-xs">
                    INR
                  </span>
                </div>
              </label>
              <FieldError id="capital-error" message={capitalError} />
            </div>

            <div className="mt-6">
              <label className="block text-sm text-on-surface-variant">
                Target Amount (₹, optional)
                <div className="relative mt-1.5">
                  <span className="absolute left-3 top-1/2 -translate-y-1/2 text-on-surface-variant text-sm">
                    ₹
                  </span>
                  <input
                    type="number"
                    min={0}
                    value={targetAmount}
                    onChange={(e) => setTargetAmount(e.target.value)}
                    aria-invalid={!!targetAmountError}
                    aria-describedby={targetAmountError ? "target-amount-error" : "target-amount-hint"}
                    className="block w-full pl-8 pr-12 py-2 border border-outline-variant rounded-lg bg-surface-container-high text-on-surface text-sm focus:outline-none focus:border-primary"
                  />
                  <span className="absolute right-3 top-1/2 -translate-y-1/2 text-on-surface-variant text-xs">
                    INR
                  </span>
                </div>
              </label>
              <p id="target-amount-hint" className="text-xs text-on-surface-variant mt-1.5">
                The sum you need by the end of the horizon. Used to estimate your chance of getting there.
              </p>
              <FieldError id="target-amount-error" message={targetAmountError} />
            </div>
          </div>
        </div>

        <button
          type="submit"
          disabled={invalid || createSession.isPending}
          className="w-full lg:max-w-md lg:mx-auto lg:flex mt-10 flex items-center justify-center gap-2 bg-primary text-on-primary rounded-md py-3 px-6 font-semibold text-sm transition-opacity hover:opacity-90 disabled:opacity-50 disabled:cursor-not-allowed"
        >
          {createSession.isPending ? (
            "Starting…"
          ) : (
            <>
              Analyze Market
              <span className="material-symbols-outlined text-lg" aria-hidden="true">
                arrow_forward
              </span>
            </>
          )}
        </button>
        <p className="text-xs text-on-surface-variant text-center mt-3">
          Agents screen the market, backtest the picks against five years of history and compile the report,
          which takes a few minutes.
        </p>

        {createSession.isError && (
          <p role="alert" className="text-error text-sm mt-3 text-center">
            Could not start analysis: {createSession.error.message}
          </p>
        )}
      </form>
    </div>
  );
}
