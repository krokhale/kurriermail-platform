import { KurrierLogo } from "@kurrier/ui";
import { lang } from "next/root-params";
import { getDictionary } from "@/lib/i18n/dictionaries";
export default async function Home() {
  const dictionary = await getDictionary();
  const locale = await lang();
  return (
    <main className="mx-auto flex min-h-svh max-w-5xl flex-col p-6 md:p-12">
      <header className="flex items-center gap-3 font-semibold">
        <KurrierLogo size={40} aria-hidden />
        {dictionary.brand}
      </header>
      <section className="my-auto max-w-xl py-20">
        <h1 className="text-4xl font-semibold tracking-tight md:text-6xl">
          {dictionary.home.title}
        </h1>
        <p className="mt-6 text-lg text-muted-foreground">{dictionary.home.description}</p>
        <div className="mt-8 flex gap-4">
          <a
            className="rounded-lg bg-primary px-5 py-3 font-medium text-primary-foreground"
            href={`/${locale}/auth/sign-in`}
          >
            {dictionary.home.signIn}
          </a>
          <a className="rounded-lg border px-5 py-3 font-medium" href={`/${locale}/auth/sign-up`}>
            {dictionary.home.signUp}
          </a>
        </div>
      </section>
    </main>
  );
}
