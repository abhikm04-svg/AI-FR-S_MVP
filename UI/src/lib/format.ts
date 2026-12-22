const MISSING = "—";

type Maybe = number | null | undefined;

const isMissing = (value: Maybe): value is null | undefined => value == null || Number.isNaN(value);

/** `12.3%`; a dash for values the backend couldn't compute (e.g. too little history). */
export function pct(value: Maybe, digits = 1): string {
  return isMissing(value) ? MISSING : `${value.toFixed(digits)}%`;
}

/** `+1.2%` / `-3.4%`, for returns and alpha where the sign carries the meaning. */
export function signedPct(value: Maybe, digits = 1): string {
  return isMissing(value) ? MISSING : `${value > 0 ? "+" : ""}${value.toFixed(digits)}%`;
}

export function num(value: Maybe, digits = 2): string {
  return isMissing(value) ? MISSING : value.toFixed(digits);
}

const INR = new Intl.NumberFormat("en-IN", { maximumFractionDigits: 0 });

/** `₹9,00,000` with Indian digit grouping. */
export function inr(value: Maybe): string {
  return isMissing(value) ? MISSING : `₹${INR.format(Math.round(value))}`;
}

/** A fraction (a 0-1 probability, a capture ratio) as a whole-number percentage. */
export function fractionPct(value: Maybe): string {
  return isMissing(value) ? MISSING : `${Math.round(value * 100)}%`;
}

const ASSET_CLASS_LABELS: Record<string, string> = { equity: "Equity", debt: "Debt", gold: "Gold" };

export function assetClassLabel(assetClass: string): string {
  return ASSET_CLASS_LABELS[assetClass] ?? assetClass;
}

export function signClass(value: Maybe): string {
  if (isMissing(value) || value === 0) return "text-on-surface-variant";
  return value > 0 ? "text-success" : "text-error";
}
