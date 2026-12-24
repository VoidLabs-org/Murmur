/** A row of options where one is chosen, as `.m-seg` in `s15-components`. */
export function SegmentedControl<T extends string>({
  label,
  options,
  value,
  onChange,
}: {
  /** What screen readers call the group. */
  label: string;
  options: { value: T; label: string }[];
  value: T;
  onChange: (value: T) => void;
}) {
  return (
    <div
      role="group"
      aria-label={label}
      className="rounded-panel border-border bg-sidebar flex border p-0.5"
    >
      {options.map((option) => {
        const on = option.value === value;
        return (
          <button
            key={option.value}
            type="button"
            aria-pressed={on}
            onClick={() => {
              onChange(option.value);
            }}
            className={`h-7.5 flex-1 rounded-tag cursor-pointer px-3.5 text-center font-semibold ${
              on ? "bg-surface text-primary ring-border ring-1" : "text-muted"
            }`}
          >
            {option.label}
          </button>
        );
      })}
    </div>
  );
}
