import { useEffect, useState } from "react";
import { ApiError, getSession, sessionStreamUrl } from "../lib/apiClient";

export interface StreamStatus {
  sessionStatus: string;
  nodeStatus: string | null;
  /** Set once a run has failed: which agent it stopped in, and the user-facing reason. */
  failedStep: string | null;
  errorMessage: string | null;
}

/** Consecutive stream errors tolerated (the browser reconnects on its own) before polling instead. */
const MAX_STREAM_ERRORS = 3;
const POLL_INTERVAL_MS = 3000;
const POLL_MAX_MS = 20 * 60 * 1000;

const isTerminal = (sessionStatus: string) => sessionStatus === "completed" || sessionStatus === "failed";

interface StreamPayload {
  session_status: string;
  node_status: string | null;
  failed_step?: string | null;
  error_message?: string | null;
}

/** Subscribes to a session's SSE progress stream. Falls back to polling the
 * session if the stream keeps failing, and stops once the session reaches a
 * terminal status; the underlying background run is unaffected by the browser
 * disconnecting (plan.md Section 4). */
export function useAnalysisStream(sessionId: string | undefined): StreamStatus | null {
  const [status, setStatus] = useState<StreamStatus | null>(null);

  useEffect(() => {
    if (!sessionId) return;
    setStatus(null);

    const source = new EventSource(sessionStreamUrl(sessionId));
    let stopped = false;
    let streamErrors = 0;
    let pollTimer: ReturnType<typeof setTimeout> | undefined;

    const stop = () => {
      stopped = true;
      source.close();
      clearTimeout(pollTimer);
    };

    const startPolling = () => {
      if (pollTimer !== undefined) return;
      const giveUpAt = Date.now() + POLL_MAX_MS;

      const poll = async () => {
        try {
          const session = await getSession(sessionId);
          if (stopped) return;
          setStatus({
            sessionStatus: session.status,
            nodeStatus: null,
            failedStep: null,
            errorMessage: session.error_message,
          });
          if (isTerminal(session.status)) return stop();
        } catch (error) {
          if (stopped) return;
          if (error instanceof ApiError && error.status === 404) {
            setStatus({
              sessionStatus: "failed",
              nodeStatus: null,
              failedStep: null,
              errorMessage: "This analysis could not be found.",
            });
            return stop();
          }
        }
        if (Date.now() > giveUpAt) return stop();
        pollTimer = setTimeout(poll, POLL_INTERVAL_MS);
      };

      pollTimer = setTimeout(poll, 0);
    };

    source.addEventListener("status", ((event: MessageEvent) => {
      const data = JSON.parse(event.data) as StreamPayload;
      streamErrors = 0;
      setStatus({
        sessionStatus: data.session_status,
        nodeStatus: data.node_status ?? null,
        failedStep: data.failed_step ?? null,
        errorMessage: data.error_message ?? null,
      });
      if (isTerminal(data.session_status)) stop();
    }) as EventListener);

    source.addEventListener("error", () => {
      if (stopped) return;
      streamErrors += 1;
      if (source.readyState === EventSource.CLOSED || streamErrors >= MAX_STREAM_ERRORS) {
        source.close();
        startPolling();
      }
    });

    return stop;
  }, [sessionId]);

  return status;
}
