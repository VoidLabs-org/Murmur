import { useId } from "react";

/** A labelled drop-down list, drawn as the chips under "Invites" in `s09-srv-roles`. */
export function Select<T extends string>({
  label,
  options,
  value,
  onChange,
}: {
  label: string;
  options: { value: T; label: string }[];
  value: T;
  onChange: (value: T) => void;
}) {
  const id = useId();
  return (
    <div className="min-w-0 flex-1">
      <label htmlFor={id} className="text-secondary text-field-label mb-1.5 block font-semibold">
        {label}
      </label>
      <select
        id={id}
        value={value}
        onChange={(event) => {
          // The options are all of type T, so the chosen value is one of them.
          onChange(event.target.value as T);
        }}
        className="rounded-panel border-border bg-surface text-secondary text-field-label focus:border-accent h-8 w-full cursor-pointer border px-2.5 outline-none"
      >
        {options.map((option) => (
          <option key={option.value} value={option.value}>
            {option.label}
          </option>
        ))}
      </select>
    </div>
  );
}
