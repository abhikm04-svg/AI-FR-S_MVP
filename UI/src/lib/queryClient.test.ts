import { describe, expect, it } from "vitest";
import { ApiError } from "./apiClient";
import { createQueryClient, shouldRetry } from "./queryClient";

describe("shouldRetry", () => {
  it("never retries a client error", () => {
    expect(shouldRetry(0, new ApiError(404, "Session not found"))).toBe(false);
    expect(shouldRetry(0, new ApiError(429, "Too many runs"))).toBe(false);
  });

  it("retries server and network failures a couple of times, then stops", () => {
    expect(shouldRetry(0, new ApiError(502, "Market data down"))).toBe(true);
    expect(shouldRetry(1, new TypeError("Failed to fetch"))).toBe(true);
    expect(shouldRetry(2, new TypeError("Failed to fetch"))).toBe(false);
  });

  it("is the query client's default", () => {
    expect(createQueryClient().getDefaultOptions().queries?.retry).toBe(shouldRetry);
  });
});
