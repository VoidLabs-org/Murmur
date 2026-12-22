/** Fills the message area when there is nothing to show, such as a server without channels. */
export function ChatNotice({ title, body }: { title: string; body: string }) {
  return (
    <div className="flex flex-1 flex-col items-center justify-center gap-1.5 p-8 text-center">
      <h1 className="text-heading font-semibold">{title}</h1>
      <p className="text-muted max-w-80">{body}</p>
    </div>
  );
}
