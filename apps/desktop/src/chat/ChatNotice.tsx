import type { ReactNode } from "react";

/**
 * Fills the message area when there is nothing to show, such as a server without channels.
 * `children` are buttons under the text.
 */
export function ChatNotice({
  title,
  body,
  children,
}: {
  title: string;
  body: string;
  children?: ReactNode;
}) {
  return (
    <div className="flex flex-1 flex-col items-center justify-center gap-1.5 p-8 text-center">
      <h1 className="text-heading font-semibold">{title}</h1>
      <p className="text-muted max-w-80">{body}</p>
      {children && <div className="mt-3.5 flex gap-2">{children}</div>}
    </div>
  );
}
