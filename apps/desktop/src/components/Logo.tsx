export function Logo({ size = 28 }: { size?: number }) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 48 48"
      fill="currentColor"
      aria-hidden="true"
      className="text-accent flex-none"
    >
      <rect x="5" y="19" width="6" height="10" rx="3" />
      <rect x="15" y="8" width="6" height="32" rx="3" />
      <rect x="25" y="14" width="6" height="20" rx="3" />
      <rect x="35" y="20" width="6" height="8" rx="3" />
    </svg>
  );
}
