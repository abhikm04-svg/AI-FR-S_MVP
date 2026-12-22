import { type ReactNode, useId } from "react";

interface ResultsSectionProps {
  icon: string;
  title: string;
  subtitle?: string;
  children: ReactNode;
}

export function ResultsSection({ icon, title, subtitle, children }: ResultsSectionProps) {
  const headingId = useId();
  return (
    <section
      aria-labelledby={headingId}
      className="bg-surface-container-low rounded-xl shadow-sm border border-outline-variant/40 p-6"
    >
      <header className="mb-4 border-b border-outline-variant/30 pb-3">
        <h3 id={headingId} className="font-headline font-semibold text-on-surface flex items-center gap-2">
          <span className="material-symbols-outlined text-primary" aria-hidden="true">
            {icon}
          </span>
          {title}
        </h3>
        {subtitle && <p className="text-xs text-on-surface-variant mt-1">{subtitle}</p>}
      </header>
      {children}
    </section>
  );
}
