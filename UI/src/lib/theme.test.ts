import { afterEach, describe, expect, it, vi } from "vitest";
import { CATEGORICAL_DARK, CATEGORICAL_LIGHT, CHART_INK, categoricalColors, chartInk, usePrefersDark } from "./theme";

describe("theme", () => {
  afterEach(() => vi.unstubAllGlobals());

  it("has a light and a dark set of chart colours", () => {
    expect(categoricalColors(true)).toBe(CATEGORICAL_DARK);
    expect(categoricalColors(false)).toBe(CATEGORICAL_LIGHT);
    expect(chartInk(true)).toBe(CHART_INK.dark);
    expect(chartInk(false)).toBe(CHART_INK.light);
  });

  it.each([true, false])("follows the system preference (%s)", (matches) => {
    vi.stubGlobal("window", { matchMedia: () => ({ matches }) });
    expect(usePrefersDark()).toBe(matches);
  });

  it("assumes light where the preference can't be asked", () => {
    vi.stubGlobal("window", {});
    expect(usePrefersDark()).toBe(false);
    vi.stubGlobal("window", undefined);
    expect(usePrefersDark()).toBe(false);
  });
});
