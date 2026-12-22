import type { IconName } from "./Icon";
import { Icon } from "./Icon";

/** A square button with only an icon, as in the user bar. `label` is what screen readers say. */
export function IconButton({
  icon,
  label,
  onClick,
}: {
  icon: IconName;
  label: string;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      aria-label={label}
      title={label}
      onClick={onClick}
      className="rounded-panel text-muted hover:bg-surface-hover hover:text-primary grid size-8 flex-none cursor-pointer place-items-center"
    >
      <Icon name={icon} size={18} />
    </button>
  );
}
