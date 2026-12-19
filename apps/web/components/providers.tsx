"use client";
import { TooltipProvider } from "@kurrier/ui/components/tooltip";
import { createMantineCssTheme } from "@kurrier/ui/mantine";
import { BetaLabProvider } from "@kurrier/ui/provider";
import type { ReactNode } from "react";
import { useEffect, useState } from "react";
export function Providers({ children }: { children: ReactNode }) {
  const [scheme, setScheme] = useState<"light" | "dark">("light");
  useEffect(() => {
    const update = () =>
      setScheme(document.documentElement.classList.contains("dark") ? "dark" : "light");
    update();
    const observer = new MutationObserver(update);
    observer.observe(document.documentElement, { attributes: true, attributeFilter: ["class"] });
    return () => observer.disconnect();
  }, []);
  return (
    <BetaLabProvider
      mantine={{
        ...createMantineCssTheme({
          palette: [
            "#f5f3ff",
            "#ede9fe",
            "#ddd6fe",
            "#c4b5fd",
            "#a78bfa",
            "#8b5cf6",
            "#7c3aed",
            "#6d28d9",
            "#5b21b6",
            "#4c1d95",
          ],
          primary: "var(--primary)",
          primaryForeground: "var(--primary-foreground)",
        }),
        forceColorScheme: scheme,
      }}
    >
      <TooltipProvider>{children}</TooltipProvider>
    </BetaLabProvider>
  );
}
