import type { IconName } from "./Icon";
import { Icon } from "./Icon";

/**
 * A square button with only an icon, as in the user bar. `label` is what screen readers say.
 * `active` draws the icon brighter, as the member list button does while the list shows.
 */
export function IconButton({
  icon,
  label,
  onClick,
  active = false,
}: {
  icon: IconName;
  label: string;
  onClick: () => void;
  active?: boolean;
}) {
  return (
    <button
      type="button"
      aria-label={label}
      title={label}
      onClick={onClick}
      className={`rounded-panel hover:bg-surface-hover hover:text-primary grid size-8 flex-none cursor-pointer place-items-center ${
        active ? "text-primary" : "text-muted"
      }`}
    >
      <Icon name={icon} size={18} />
    </button>
  );
}
