const STRENGTH_COLOURS = ["bg-danger", "bg-idle", "bg-online", "bg-online"] as const;

export function StrengthMeter({ level, label }: { level: number; label: string }) {
  return (
    <div>
      <div className="flex gap-1" aria-hidden="true">
        {[1, 2, 3, 4].map((step) => (
          <span
            key={step}
            className={`h-1 flex-1 rounded-full ${step <= level ? STRENGTH_COLOURS[level - 1] : "bg-surface-hover"}`}
          />
        ))}
      </div>
      <p className="text-muted text-small mt-1.5">Strength: {label.toLowerCase()}</p>
    </div>
  );
}
