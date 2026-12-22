import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  API_BASE_URL,
  ApiError,
  createSession,
  errorMessageFromBody,
  getPriceHistory,
  getSession,
  getUserId,
  listSessions,
  sessionStreamUrl,
  startRun,
} from "./apiClient";

const fetchMock = vi.fn();

function respond(status: number, body: string, statusText = "") {
  fetchMock.mockResolvedValueOnce(new Response(body || null, { status, statusText }));
}

beforeEach(() => {
  localStorage.clear();
  fetchMock.mockReset();
  vi.stubGlobal("fetch", fetchMock);
});

afterEach(() => {
  vi.unstubAllGlobals();
  vi.unstubAllEnvs();
  vi.restoreAllMocks();
});

describe("getUserId", () => {
  it("creates an id once and keeps using it", () => {
    const first = getUserId();
    expect(first).toMatch(/^[0-9a-f-]{36}$/);
    expect(getUserId()).toBe(first);
    expect(localStorage.getItem("finagents.user_id")).toBe(first);
  });
});

describe("requests", () => {
  it("posts a new session as JSON with the caller's identity", async () => {
    respond(200, JSON.stringify({ id: "s1" }));
    const body = { instruments: ["Stocks"], risk: "Moderate", target_return: "12", goal_type: "retirement", horizon_years: 20 };

    await expect(createSession(body)).resolves.toEqual({ id: "s1" });

    const [url, init] = fetchMock.mock.calls[0];
    expect(url).toBe(`${API_BASE_URL}/api/sessions`);
    expect(init.method).toBe("POST");
    expect(JSON.parse(init.body)).toEqual(body);
    expect(init.headers).toMatchObject({ "Content-Type": "application/json", "X-User-Id": getUserId() });
  });

  it.each([
    ["startRun", () => startRun("s1"), "/api/sessions/s1/run"],
    ["getSession", () => getSession("s1"), "/api/sessions/s1"],
    ["listSessions", () => listSessions(), "/api/sessions"],
    ["getPriceHistory", () => getPriceHistory("s1"), "/api/sessions/s1/price-history"],
  ])("%s calls its route", async (_, call, path) => {
    respond(200, "{}");
    await call();
    expect(fetchMock.mock.calls[0][0]).toBe(`${API_BASE_URL}${path}`);
  });

  it("returns nothing for an empty 204 response", async () => {
    respond(204, "");
    await expect(startRun("s1")).resolves.toBeUndefined();
  });

  it("raises the server's explanation with its status code", async () => {
    respond(429, JSON.stringify({ detail: "Too many runs" }), "Too Many Requests");
    const error = await startRun("s1").catch((e: unknown) => e);
    expect(error).toBeInstanceOf(ApiError);
    expect(error).toMatchObject({ status: 429, message: "Too many runs", name: "ApiError" });
  });

  it("falls back to the status text when the error body can't be read", async () => {
    fetchMock.mockResolvedValueOnce({
      ok: false,
      status: 502,
      statusText: "Bad Gateway",
      text: () => Promise.reject(new Error("stream broke")),
    });
    await expect(listSessions()).rejects.toThrow("Bad Gateway");
  });

  it("still says something when there is neither a body nor a status text", async () => {
    respond(500, "");
    await expect(listSessions()).rejects.toThrow("Request failed");
  });
});

describe("errorMessageFromBody", () => {
  it.each([
    ["", "fallback"],
    ["<html>gateway</html>", "<html>gateway</html>"],
    ["null", "fallback"],
    ['{"other": 1}', "fallback"],
    ['{"detail": "No such session"}', "No such session"],
    ['{"detail": [{"loc": ["body", "capital"], "msg": "must be positive"}]}', "capital: must be positive"],
    ['{"detail": [{"msg": "first"}, {"loc": ["body"], "msg": "second"}]}', "first; second"],
    ['{"detail": [{"loc": ["body", "x"]}]}', "fallback"],
  ])("turns %j into %j", (body, message) => {
    expect(errorMessageFromBody(body, "fallback")).toBe(message);
  });
});

describe("sessionStreamUrl", () => {
  it("carries the identity in the query, since EventSource can't send headers", () => {
    localStorage.setItem("finagents.user_id", "a b");
    expect(sessionStreamUrl("s1")).toBe(`${API_BASE_URL}/api/sessions/s1/stream?user_id=a%20b`);
  });
});

describe("the API address", () => {
  async function load(env: { PROD: boolean; url?: string }) {
    vi.resetModules();
    vi.stubEnv("PROD", env.PROD);
    vi.stubEnv("VITE_API_BASE_URL", env.url as string);
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    const client = await import("./apiClient");
    return { client, warn };
  }

  it("warns when a production build was not told where the API is", async () => {
    const { client, warn } = await load({ PROD: true });
    expect(client.API_BASE_URL).toBe("http://localhost:8000");
    expect(warn).toHaveBeenCalledWith(expect.stringContaining("VITE_API_BASE_URL is not set"));
  });

  it("uses the configured address without warning", async () => {
    const { client, warn } = await load({ PROD: true, url: "https://api.example.test" });
    expect(client.API_BASE_URL).toBe("https://api.example.test");
    expect(warn).not.toHaveBeenCalled();
  });
});
