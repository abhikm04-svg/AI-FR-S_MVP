import { describe, expect, it } from "vitest";
import { assetClassLabel, fractionPct, inr, num, pct, signClass, signedPct } from "./format";

describe("format", () => {
  it("shows a dash instead of a number the backend couldn't compute", () => {
    expect(pct(null)).toBe("—");
    expect(num(undefined)).toBe("—");
    expect(inr(NaN)).toBe("—");
    expect(fractionPct(null)).toBe("—");
    expect(signedPct(undefined)).toBe("—");
  });

  it("formats percentages with a sign where it matters", () => {
    expect(pct(12.345)).toBe("12.3%");
    expect(pct(-3.14159, 2)).toBe("-3.14%");
    expect(signedPct(1.24)).toBe("+1.2%");
    expect(signedPct(-3.4)).toBe("-3.4%");
    expect(signedPct(0)).toBe("0.0%");
  });

  it("groups rupees the Indian way", () => {
    expect(inr(900000)).toBe("₹9,00,000");
    expect(inr(12345678.6)).toBe("₹1,23,45,679");
  });

  it("turns a fraction into a whole-number percentage", () => {
    expect(fractionPct(0.624)).toBe("62%");
    expect(fractionPct(0.88)).toBe("88%");
  });

  it("labels asset classes, passing unknown ones through", () => {
    expect(assetClassLabel("debt")).toBe("Debt");
    expect(assetClassLabel("crypto")).toBe("crypto");
  });

  it("colours gains and losses", () => {
    expect(signClass(2)).toBe("text-success");
    expect(signClass(-2)).toBe("text-error");
    expect(signClass(null)).toBe("text-on-surface-variant");
  });
});
