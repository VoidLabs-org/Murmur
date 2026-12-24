import type { ReactNode } from "react";
import { useEffect, useId } from "react";

/**
 * A modal over the app, as in `s15-components`. Escape or a click on the scrim closes it.
 * `description` sits under the title and is what screen readers read with it.
 */
export function Dialog({
  title,
  description,
  onClose,
  children,
}: {
  title: string;
  description?: string;
  onClose: () => void;
  children: ReactNode;
}) {
  const titleId = useId();
  const descriptionId = useId();

  useEffect(() => {
    function onKeyDown(event: KeyboardEvent) {
      if (event.key === "Escape") onClose();
    }
    document.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("keydown", onKeyDown);
    };
  }, [onClose]);

  return (
    <div
      className="bg-scrim fixed inset-0 z-10 grid place-items-center p-4"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        aria-describedby={description ? descriptionId : undefined}
        className="rounded-modal border-border bg-sidebar shadow-pop w-full max-w-100 border p-5"
      >
        <h2 id={titleId} className="text-heading font-semibold">
          {title}
        </h2>
        {description && (
          <p id={descriptionId} className="text-muted mt-1.5">
            {description}
          </p>
        )}
        <div className="mt-4">{children}</div>
      </div>
    </div>
  );
}
