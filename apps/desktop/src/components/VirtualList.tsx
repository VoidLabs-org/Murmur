import type { ReactNode } from "react";
import { useLayoutEffect, useRef, useState } from "react";

/** Rows drawn above and below the visible ones, so that scrolling shows no gap. */
const OVERSCAN = 6;

/**
 * A scrolling list that draws only the rows in view. Every row has the same height, `rowHeight`
 * pixels. Each row is a list item that screen readers announce as `rowLabel` says.
 */
export function VirtualList<T>({
  items,
  rowHeight,
  rowKey,
  rowLabel,
  renderRow,
  label,
  className = "",
}: {
  items: readonly T[];
  rowHeight: number;
  rowKey: (item: T) => string;
  rowLabel: (item: T) => string;
  renderRow: (item: T) => ReactNode;
  /** What screen readers call the list. */
  label: string;
  className?: string;
}) {
  const scroller = useRef<HTMLDivElement>(null);
  const [scrollTop, setScrollTop] = useState(0);
  const [height, setHeight] = useState(0);

  useLayoutEffect(() => {
    const element = scroller.current;
    if (!element) return;
    const measure = () => {
      setHeight(element.clientHeight);
    };
    measure();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => {
      observer.disconnect();
    };
  }, []);

  // Before the first layout, assume the list fills the window.
  const viewport = height || window.innerHeight;
  const first = Math.max(0, Math.floor(scrollTop / rowHeight) - OVERSCAN);
  const last = Math.min(items.length, Math.ceil((scrollTop + viewport) / rowHeight) + OVERSCAN);

  return (
    <div
      ref={scroller}
      className={`overflow-y-auto ${className}`}
      onScroll={(event) => {
        setScrollTop(event.currentTarget.scrollTop);
      }}
    >
      <div
        role="list"
        aria-label={label}
        className="relative"
        style={{ height: items.length * rowHeight }}
      >
        {items.slice(first, last).map((item, offset) => {
          const index = first + offset;
          return (
            <div
              key={rowKey(item)}
              role="listitem"
              aria-label={rowLabel(item)}
              aria-setsize={items.length}
              aria-posinset={index + 1}
              className="absolute inset-x-0"
              style={{ top: index * rowHeight, height: rowHeight }}
            >
              {renderRow(item)}
            </div>
          );
        })}
      </div>
    </div>
  );
}
