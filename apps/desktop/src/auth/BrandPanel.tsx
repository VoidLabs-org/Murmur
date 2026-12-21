import { Logo } from "../components/Logo";

export function BrandPanel() {
  return (
    <div className="bg-rail border-border flex w-[560px] min-w-0 flex-col justify-between overflow-hidden border-r p-14">
      <div className="flex items-center gap-3">
        <Logo size={32} />
        <span className="text-wordmark font-bold tracking-[-0.01em]">Murmur</span>
      </div>
      <div>
        <h2 className="text-display font-bold tracking-[-0.02em]">
          Conversation,
          <br />
          without the noise.
        </h2>
        <p className="text-secondary text-heading mt-4 max-w-[400px]">
          Servers, direct messages and AI catch-ups in one calm desktop app.
        </p>
      </div>
      <SoundBars />
    </div>
  );
}

// The top and opacity of each bar in the design's 374 by 180 drawing. All end at y = 170.
const BARS = [
  [140, 0.18],
  [108, 0.39],
  [60, 0.25],
  [94, 0.46],
  [20, 0.32],
  [74, 0.18],
  [118, 0.39],
  [42, 0.25],
  [100, 0.46],
  [132, 0.32],
  [152, 0.18],
] as const;

function SoundBars() {
  return (
    <svg
      width="374"
      height="180"
      viewBox="0 0 374 180"
      fill="currentColor"
      aria-hidden="true"
      className="text-accent flex-none"
    >
      {BARS.map(([top, opacity], index) => (
        <rect
          key={index}
          x={index * 34}
          y={top}
          width="18"
          height={170 - top}
          rx="9"
          opacity={opacity}
        />
      ))}
    </svg>
  );
}
