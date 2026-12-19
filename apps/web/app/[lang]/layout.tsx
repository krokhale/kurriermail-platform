import "@kurrier/ui/styles.css";
import "@mantine/core/styles.css";
import { hasLocale, locales } from "@kurrier/i18n";
import type { Metadata } from "next";
import { notFound } from "next/navigation";
import { Providers } from "@/components/providers";
export const metadata: Metadata = {
  title: { default: "Kurrier Mail", template: "%s · Kurrier Mail" },
  description: "Hosted mail for your workspace.",
};
export function generateStaticParams() {
  return locales.map((lang) => ({ lang }));
}
const appearance = `try{if(localStorage.getItem('kurriermail.mode')==='dark')document.documentElement.classList.add('dark')}catch{}`;
export default async function RootLayout({ children, params }: LayoutProps<"/[lang]">) {
  const { lang } = await params;
  if (!hasLocale(lang)) notFound();
  return (
    <html lang={lang} suppressHydrationWarning>
      <head>
        {/* biome-ignore lint/security/noDangerouslySetInnerHtml: Static appearance bootstrap contains no request or user data. */}
        <script dangerouslySetInnerHTML={{ __html: appearance }} />
      </head>
      <body>
        <Providers>{children}</Providers>
      </body>
    </html>
  );
}
