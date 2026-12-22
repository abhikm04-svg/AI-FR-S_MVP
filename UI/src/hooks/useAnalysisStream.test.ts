import { act, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ApiError, getSession } from "../lib/apiClient";
import { useAnalysisStream } from "./useAnalysisStream";

vi.mock("../lib/apiClient", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../lib/apiClient")>()),
  getSession: vi.fn(),
}));

class MockEventSource {
  static CONNECTING = 0;
  static OPEN = 1;
  static CLOSED = 2;
  static instances: MockEventSource[] = [];
  listeners: Record<string, EventListener[]> = {};
  closed = false;
  readyState = MockEventSource.CONNECTING;

  constructor(public url: string) {
    MockEventSource.instances.push(this);
  }

  addEventListener(type: string, listener: EventListener) {
    (this.listeners[type] ??= []).push(listener);
  }

  emit(type: string, data?: unknown) {
    for (const listener of this.listeners[type] ?? []) {
      listener({ data: JSON.stringify(data) } as MessageEvent);
    }
  }

  close() {
    this.closed = true;
    this.readyState = MockEventSource.CLOSED;
  }
}

const running = { session_status: "running", node_status: "researching" };

beforeEach(() => {
  MockEventSource.instances = [];
  vi.stubGlobal("EventSource", MockEventSource);
  vi.mocked(getSession).mockReset();
});

afterEach(() => vi.useRealTimers());

describe("useAnalysisStream", () => {
  it("returns null before any event arrives", () => {
    const { result } = renderHook(() => useAnalysisStream("session-1"));
    expect(result.current).toBeNull();
  });

  it("connects with the caller's identity in the URL, since EventSource can't send headers", () => {
    renderHook(() => useAnalysisStream("session-1"));
    expect(MockEventSource.instances[0].url).toMatch(/\/api\/sessions\/session-1\/stream\?user_id=.+/);
  });

  it("updates status from a status event", () => {
    const { result } = renderHook(() => useAnalysisStream("session-1"));
    act(() => MockEventSource.instances[0].emit("status", running));
    expect(result.current).toEqual({
      sessionStatus: "running",
      nodeStatus: "researching",
      failedStep: null,
      errorMessage: null,
    });
  });

  it("closes the connection once the session completes", () => {
    renderHook(() => useAnalysisStream("session-1"));
    const source = MockEventSource.instances[0];
    act(() => source.emit("status", { session_status: "completed", node_status: null }));
    expect(source.closed).toBe(true);
  });

  it("carries a failed run's step and reason", () => {
    const { result } = renderHook(() => useAnalysisStream("session-1"));
    act(() =>
      MockEventSource.instances[0].emit("status", {
        session_status: "failed",
        node_status: null,
        failed_step: "backtester",
        error_message: "No portfolio could be built",
      }),
    );
    expect(result.current).toMatchObject({ failedStep: "backtester", errorMessage: "No portfolio could be built" });
  });

  it("does nothing when sessionId is undefined", () => {
    renderHook(() => useAnalysisStream(undefined));
    expect(MockEventSource.instances).toHaveLength(0);
  });

  describe("when the stream fails", () => {
    beforeEach(() => vi.useFakeTimers());

    it("lets the browser reconnect after a one-off error", () => {
      renderHook(() => useAnalysisStream("session-1"));
      const source = MockEventSource.instances[0];
      act(() => source.emit("error"));
      expect(source.closed).toBe(false);
      expect(getSession).not.toHaveBeenCalled();
    });

    it("polls the session instead once the stream is refused outright", async () => {
      vi.mocked(getSession).mockResolvedValue({
        id: "session-1", thread_id: "t", goal: "g", created_at: "", status: "failed", error_message: "Too slow",
      });
      const { result } = renderHook(() => useAnalysisStream("session-1"));
      const source = MockEventSource.instances[0];
      source.readyState = MockEventSource.CLOSED;

      await act(async () => {
        source.emit("error");
        await vi.advanceTimersByTimeAsync(10);
      });

      expect(getSession).toHaveBeenCalledWith("session-1");
      expect(result.current).toMatchObject({ sessionStatus: "failed", errorMessage: "Too slow" });
    });

    it("falls back to polling after repeated errors, and stops when the run finishes", async () => {
      vi.mocked(getSession)
        .mockResolvedValueOnce({
          id: "session-1", thread_id: "t", goal: "g", created_at: "", status: "running", error_message: null,
        })
        .mockResolvedValue({
          id: "session-1", thread_id: "t", goal: "g", created_at: "", status: "completed", error_message: null,
        });
      const { result } = renderHook(() => useAnalysisStream("session-1"));
      const source = MockEventSource.instances[0];

      await act(async () => {
        source.emit("error");
        source.emit("error");
        source.emit("error");
        await vi.advanceTimersByTimeAsync(10);
      });
      expect(result.current?.sessionStatus).toBe("running");

      await act(async () => {
        await vi.advanceTimersByTimeAsync(3100);
      });
      expect(result.current?.sessionStatus).toBe("completed");

      await act(async () => {
        await vi.advanceTimersByTimeAsync(10_000);
      });
      expect(getSession).toHaveBeenCalledTimes(2);
    });

    it("reports a session that no longer exists as failed", async () => {
      vi.mocked(getSession).mockRejectedValue(new ApiError(404, "Session not found"));
      const { result } = renderHook(() => useAnalysisStream("session-1"));
      const source = MockEventSource.instances[0];
      source.readyState = MockEventSource.CLOSED;

      await act(async () => {
        source.emit("error");
        await vi.advanceTimersByTimeAsync(10);
      });

      expect(result.current).toMatchObject({ sessionStatus: "failed", errorMessage: "This analysis could not be found." });
    });
  });
});

describe("useAnalysisStream edges", () => {
  beforeEach(() => vi.useFakeTimers());

  const session = (status: string) => ({
    id: "session-1", thread_id: "t", goal: "g", created_at: "", status, error_message: null,
  });

  function refused() {
    const rendered = renderHook(() => useAnalysisStream("session-1"));
    const source = MockEventSource.instances[0];
    source.readyState = MockEventSource.CLOSED;
    return { ...rendered, source };
  }

  it("treats missing details in an event as unknown", () => {
    const { result } = renderHook(() => useAnalysisStream("session-1"));
    act(() => MockEventSource.instances[0].emit("status", { session_status: "pending" }));
    expect(result.current).toEqual({ sessionStatus: "pending", nodeStatus: null, failedStep: null, errorMessage: null });
  });

  it("ignores errors once the run has finished", async () => {
    const { source } = refused();
    await act(async () => {
      source.emit("status", { session_status: "completed", node_status: null });
      source.emit("error");
      await vi.advanceTimersByTimeAsync(10);
    });
    expect(getSession).not.toHaveBeenCalled();
  });

  it("starts polling only once however many errors follow", async () => {
    vi.mocked(getSession).mockResolvedValue(session("running"));
    const { source } = refused();
    await act(async () => {
      source.emit("error");
      source.emit("error");
      await vi.advanceTimersByTimeAsync(10);
    });
    expect(getSession).toHaveBeenCalledTimes(1);
  });

  it.each([
    ["an answer", () => Promise.resolve(session("running"))],
    ["a failure", () => Promise.reject(new Error("offline"))],
  ])("drops %s that arrives after the page was left", async (_, outcome) => {
    let release: () => void = () => {};
    vi.mocked(getSession).mockReturnValue(new Promise((resolve) => (release = () => resolve(outcome()))));
    const { source, unmount, result } = refused();
    await act(async () => {
      source.emit("error");
      await vi.advanceTimersByTimeAsync(10);
    });
    unmount();
    await act(async () => {
      release();
      await vi.advanceTimersByTimeAsync(10_000);
    });
    expect(result.current).toBeNull();
    expect(getSession).toHaveBeenCalledTimes(1);
  });

  it("keeps polling through temporary failures, then gives up after twenty minutes", async () => {
    vi.mocked(getSession).mockRejectedValue(new ApiError(502, "Bad Gateway"));
    const { source, result } = refused();
    await act(async () => {
      source.emit("error");
      await vi.advanceTimersByTimeAsync(6100);
    });
    expect(getSession).toHaveBeenCalledTimes(3);
    expect(result.current).toBeNull();

    await act(async () => {
      await vi.advanceTimersByTimeAsync(21 * 60 * 1000);
    });
    const calls = vi.mocked(getSession).mock.calls.length;
    await act(async () => {
      await vi.advanceTimersByTimeAsync(60_000);
    });
    expect(getSession).toHaveBeenCalledTimes(calls);
  });
});
