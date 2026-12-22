/**
 * Typed fetch wrapper for the FastAPI backend. Hand-written rather than
 * codegen'd (openapi-typescript) -- the API surface is small enough that a
 * build-time codegen step against a running server isn't worth the
 * tooling weight.
 */

const API_BASE_URL: string = import.meta.env.VITE_API_BASE_URL ?? "http://localhost:8000";

if (import.meta.env.PROD && !import.meta.env.VITE_API_BASE_URL) {
  console.warn(
    "VITE_API_BASE_URL is not set: this production build will call http://localhost:8000, " +
      "which only works if the API runs on the same machine as the browser.",
  );
}

const USER_ID_KEY = "finagents.user_id";

/** Anonymous per-browser UUID, generated once and reused -- no login
 * screen for v1 (plan.md decisions). */
export function getUserId(): string {
  let id = localStorage.getItem(USER_ID_KEY);
  if (!id) {
    id = crypto.randomUUID();
    localStorage.setItem(USER_ID_KEY, id);
  }
  return id;
}

export type RiskProfile = string | [string, string];

export interface CreateSessionRequest {
  instruments: string[];
  risk: RiskProfile;
  target_return: string;
  goal_type: string;
  horizon_years: number;
  capital?: number;
  target_amount?: number;
}

export interface SessionSummary {
  id: string;
  thread_id: string;
  status: string;
}

export interface SessionListItem {
  id: string;
  thread_id: string;
  goal: string;
  status: string;
  created_at: string;
}

export interface AssetMetrics {
  ticker: string;
  name: string;
  last_price_inr: number;
  return_1y_pct: number;
  volatility_pct: number;
  sharpe_ratio: number;
  trend: string;
  market_cap_cr: string;
  pe_ratio: string;
  pb_ratio: string;
  debt_to_equity: string;
  roe: string;
  eps_ttm: string;
  dividend_yield: string;
  expense_ratio: string;
  // Optional: sessions checkpointed before these fields existed may lack them.
  instrument_type?: string;
  asset_class?: string;
  history_years?: number | null;
  cagr_pct?: number | null;
  sharpe_hist?: number | null;
  sortino_ratio?: number | null;
  calmar_ratio?: number | null;
  max_drawdown_pct?: number | null;
  vol_hist_pct?: number | null;
  var_95_pct?: number | null;
  rolling_1y_positive_pct?: number | null;
  worst_rolling_1y_pct?: number | null;
  goal_score?: number | null;
  benchmark?: string | null;
  alpha_pct?: number | null;
  beta?: number | null;
  tracking_error_pct?: number | null;
  information_ratio?: number | null;
  up_capture?: number | null;
  down_capture?: number | null;
}

export interface GoalAssessment {
  goal_type: string;
  goal_label: string;
  horizon_years: number;
  ideal_mix: Record<string, number>;
  target_mix: Record<string, number>;
  effective_max_volatility_pct: number;
  goal_volatility_cap_pct: number;
  user_volatility_cap_pct: number;
  max_drawdown_limit_pct: number;
  min_history_years: number;
  score_weights: Record<string, number>;
  candidates_considered: number;
  candidates_eligible: number;
  constraints: string[];
  warnings: string[];
}

export interface PortfolioPosition {
  ticker: string;
  name: string;
  instrument_type: string;
  asset_class: string;
  weight_pct: number;
  goal_score?: number | null;
  amount_inr?: number | null;
}

export interface PortfolioStats {
  total_return_pct: number;
  cagr_pct: number;
  volatility_pct: number;
  sharpe_ratio: number;
  sortino_ratio: number;
  calmar_ratio: number;
  max_drawdown_pct: number;
  max_drawdown_days: number;
  var_95_pct: number;
  cvar_95_pct: number;
}

export interface RelativeStats {
  alpha_pct: number;
  beta: number;
  tracking_error_pct: number;
  information_ratio: number;
  up_capture?: number | null;
  down_capture?: number | null;
  correlation: number;
}

export interface CurvePoint {
  date: string;
  portfolio: number;
  benchmark?: number | null;
}

export interface YearReturn {
  year: number;
  portfolio_pct: number;
  benchmark_pct?: number | null;
}

export interface GoalOutcome {
  horizon_years: number;
  target_description: string;
  probability_of_target?: number | null;
  probability_of_loss: number;
  p10_multiple: number;
  p50_multiple: number;
  p90_multiple: number;
  start_value_inr?: number | null;
  p10_inr?: number | null;
  p50_inr?: number | null;
  p90_inr?: number | null;
  target_inr?: number | null;
  paths: number;
  history_return_pct?: number | null;
  assumed_return_pct?: number | null;
}

export interface RuleResult {
  label: string;
  mean_excess_return_pct: number;
  hit_rate_pct: number;
  rank_correlation: number;
  /** Top group's worst fall minus its class average, in points; positive means it fell less. */
  drawdown_edge_pct?: number | null;
}

export interface ScreenValidation {
  periods: number;
  assets_per_period: number;
  goal_rule: RuleResult;
  sharpe_rule: RuleResult;
  top_group_size: number;
}

export interface OutOfSampleResult {
  periods: number;
  start: string;
  end: string;
  years: number;
  portfolio: PortfolioStats;
  benchmark?: PortfolioStats | null;
  periods_beating_benchmark: number;
}

export interface BacktestSummary {
  start: string;
  end: string;
  years: number;
  rebalance: string;
  benchmark_label: string;
  portfolio: PortfolioStats;
  benchmark?: PortfolioStats | null;
  relative?: RelativeStats | null;
  calendar_years: YearReturn[];
  curve: CurvePoint[];
  goal_outcome?: GoalOutcome | null;
  screen_validation?: ScreenValidation | null;
  out_of_sample?: OutOfSampleResult | null;
  portfolio_notes: string[];
  limitations: string[];
}

export interface SessionDetail extends SessionListItem {
  error_message: string | null;
  analyzed_metrics?: AssetMetrics[];
  final_thesis?: string;
  goal_assessment?: GoalAssessment | null;
  portfolio?: PortfolioPosition[];
  backtest?: BacktestSummary | null;
}

class ApiError extends Error {
  constructor(
    public status: number,
    message: string,
  ) {
    super(message);
    this.name = "ApiError";
  }
}

/** FastAPI errors arrive as `{"detail": "text"}` or, for 422s,
 * `{"detail": [{"loc": [...], "msg": "..."}]}`; turn either into one sentence. */
export function errorMessageFromBody(body: string, fallback: string): string {
  if (!body) return fallback;
  let parsed: unknown;
  try {
    parsed = JSON.parse(body);
  } catch {
    return body;
  }
  const detail = (parsed as { detail?: unknown } | null)?.detail;
  if (typeof detail === "string") return detail;
  if (Array.isArray(detail)) {
    const messages = detail
      .map((item) => {
        const { loc, msg } = item as { loc?: unknown[]; msg?: string };
        const field = Array.isArray(loc) ? loc.filter((p) => p !== "body").join(".") : "";
        return msg ? (field ? `${field}: ${msg}` : msg) : "";
      })
      .filter(Boolean);
    if (messages.length > 0) return messages.join("; ");
  }
  return fallback;
}

async function request<T>(path: string, init?: RequestInit): Promise<T> {
  const response = await fetch(`${API_BASE_URL}${path}`, {
    ...init,
    headers: {
      "Content-Type": "application/json",
      "X-User-Id": getUserId(),
      ...init?.headers,
    },
  });

  if (!response.ok) {
    const body = await response.text().catch(() => "");
    throw new ApiError(response.status, errorMessageFromBody(body, response.statusText || "Request failed"));
  }

  if (response.status === 204) return undefined as T;
  return (await response.json()) as T;
}

export function createSession(body: CreateSessionRequest): Promise<SessionSummary> {
  return request<SessionSummary>("/api/sessions", {
    method: "POST",
    body: JSON.stringify(body),
  });
}

export function startRun(sessionId: string): Promise<{ status: string }> {
  return request<{ status: string }>(`/api/sessions/${sessionId}/run`, { method: "POST" });
}

export function getSession(sessionId: string): Promise<SessionDetail> {
  return request<SessionDetail>(`/api/sessions/${sessionId}`);
}

export function listSessions(): Promise<SessionListItem[]> {
  return request<SessionListItem[]>("/api/sessions");
}

export interface PricePoint {
  date: string;
  value: number;
}

export function getPriceHistory(sessionId: string): Promise<Record<string, PricePoint[]>> {
  return request<Record<string, PricePoint[]>>(`/api/sessions/${sessionId}/price-history`);
}

/** EventSource can't send headers, so the stream route also accepts the id as a query param. */
export function sessionStreamUrl(sessionId: string): string {
  return `${API_BASE_URL}/api/sessions/${sessionId}/stream?user_id=${encodeURIComponent(getUserId())}`;
}

export { API_BASE_URL, ApiError };
