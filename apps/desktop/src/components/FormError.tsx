export function FormError({ message }: { message: string | null }) {
  if (!message) return null;
  return (
    <p role="alert" className="rounded-panel bg-danger-soft text-danger text-small px-3 py-2">
      {message}
    </p>
  );
}
