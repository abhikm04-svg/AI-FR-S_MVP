// Ported from Application/app.py's sidebar inputs.

export const INSTRUMENT_OPTIONS = ["Stocks", "Mutual Funds/ETFs", "Gold/Commodities"] as const;

// Must match backend/backend/agents/nodes/analyst.py's RISK_SLABS keys.
export const RISK_OPTIONS = [
  "Ultra Conservative",
  "Conservative",
  "Moderate",
  "Aggressive",
  "Very Aggressive",
  "Speculative / High Alpha",
] as const;

export const RETURN_OPTIONS = [...Array.from({ length: 25 }, (_, i) => String(i + 6)), "30+"];

// Keys must match backend/backend/analysis/goals.py's GOAL_PROFILES.
export const GOAL_OPTIONS = [
  { value: "emergency_fund", label: "Emergency fund", hint: "Money you may need at short notice" },
  { value: "home_purchase", label: "Buying a home", hint: "A fixed purchase date; protect the down payment" },
  { value: "child_education", label: "Child's education", hint: "A fixed future bill; de-risk as fees come due" },
  { value: "retirement", label: "Retirement", hint: "Long accumulation, equity-led while decades remain" },
  { value: "wealth_creation", label: "Wealth creation", hint: "No deadline; maximise long-run growth" },
  { value: "regular_income", label: "Regular income", hint: "Steady, low-drama returns to draw from" },
] as const;

// Must match the CreateSessionRequest bounds in backend/backend/api/routes/sessions.py.
export const HORIZON_YEARS_MIN = 0.5;
export const HORIZON_YEARS_MAX = 50;
export const CAPITAL_MAX_INR = 1e11;
export const TARGET_AMOUNT_MAX_INR = 1e12;
