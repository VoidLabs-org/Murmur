import type { ReactNode } from "react";

import { BrandPanel } from "./BrandPanel";

export function AuthLayout({
  title,
  subtitle,
  children,
}: {
  title: string;
  subtitle: string;
  children: ReactNode;
}) {
  return (
    <main className="bg-chat flex h-screen">
      <BrandPanel />
      {/* The form keeps its width in a small window, and the brand panel gives way. */}
      <div className="flex min-w-[464px] flex-1 overflow-y-auto p-8">
        <section className="m-auto w-full max-w-[400px]">
          <h1 className="text-headline font-bold tracking-[-0.01em]">{title}</h1>
          <p className="text-muted mt-1.5">{subtitle}</p>
          {children}
        </section>
      </div>
    </main>
  );
}
