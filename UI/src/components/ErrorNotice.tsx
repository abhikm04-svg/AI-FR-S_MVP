interface ErrorNoticeProps {
  title: string;
  error?: unknown;
  onRetry?: () => void;
}

export function ErrorNotice({ title, error, onRetry }: ErrorNoticeProps) {
  const detail = error instanceof Error ? error.message : undefined;
  return (
    <div role="alert" className="rounded-xl border border-error/30 bg-error-container/40 p-6 text-on-surface">
      <p className="font-headline font-semibold flex items-center gap-2">
        <span className="material-symbols-outlined text-error" aria-hidden="true">
          error
        </span>
        {title}
      </p>
      {detail && <p className="mt-2 text-sm text-on-surface-variant">{detail}</p>}
      {onRetry && (
        <button
          type="button"
          onClick={onRetry}
          className="mt-4 rounded-lg border border-outline-variant/40 bg-surface-container-high px-4 py-2 text-sm font-medium hover:bg-surface-container-highest"
        >
          Try again
        </button>
      )}
    </div>
  );
}
