import {
  Button,
  Card,
  CardContent,
  CardHeader,
  CardTitle,
  Input,
  KurrierLogo,
  Label,
} from "@kurrier/ui";
import { LOCALE_LABELS } from "@kurrier/ui/locales";
import type { ThemeMode, ThemeName } from "@kurrier/ui/themes";
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { catalogs, type Locale, type Messages, message } from "../i18n.js";
import type { Presentation } from "./config.js";

export type Field = {
  name: "name" | "email" | "password";
  label: string;
  type: "text" | "email" | "password";
  value?: string;
  minLength?: number;
  maxLength?: number;
  readOnly?: boolean;
  autoComplete?: string;
};
export type Form = {
  action: string;
  csrf: string;
  query: string;
  submit: string;
  fields: Field[];
  hidden?: Record<string, string>;
  provider?: boolean;
  secondary?: boolean;
};
export type Screen = {
  presentation: Presentation;
  language: Locale;
  theme: ThemeName;
  mode: ThemeMode;
  title: keyof Messages;
  path: string;
  query: string;
  forms: Form[];
  error?: keyof Messages;
  help?: (keyof Messages)[];
  notice?: keyof Messages;
  account?: { email: string; id: string };
  consent?: { client: string; destination: string; scopes: string[] };
  continueSignIn?: boolean;
};
const consentPermissions = [
  {
    scope: "openid",
    title: "consentIdentityTitle",
    description: "consentIdentityDescription",
  },
  {
    scope: "profile",
    title: "consentProfileTitle",
    description: "consentProfileDescription",
  },
  {
    scope: "email",
    title: "consentEmailTitle",
    description: "consentEmailDescription",
  },
] as const;
function href(path: string, model: Screen, language = model.language) {
  const query = new URLSearchParams(model.query);
  query.set("lang", language);
  if (path === model.path && path === "/reset-password") {
    const token = model.forms.find((form) => form.action === "/reset-password")?.hidden?.token;
    if (token) query.set("token", token);
  }
  return `${path}?${query.toString()}`;
}
function AuthForm({ form, language }: { form: Form; language: Locale }) {
  return (
    <form
      method="post"
      action={form.action}
      data-provider={form.provider ? "" : undefined}
      className="grid gap-6"
    >
      <input type="hidden" name="csrf" value={form.csrf} />
      <input type="hidden" name="oauth_query" value={form.query} />
      <input type="hidden" name="lang" value={language} />
      {Object.entries(form.hidden ?? {}).map(([name, value]) => (
        <input key={name} type="hidden" name={name} value={value} />
      ))}
      {form.fields.map(({ label, value, ...field }) => (
        <div className="grid gap-3" key={field.name}>
          <Label htmlFor={field.name}>{label}</Label>
          <Input
            id={field.name}
            {...field}
            defaultValue={field.type === "password" ? undefined : value}
            required
          />
        </div>
      ))}
      <Button
        className="w-full"
        variant={form.secondary ? "outline" : "default"}
        type="submit"
        disabled={Boolean(form.provider)}
      >
        {form.submit}
      </Button>
    </form>
  );
}
function LanguageMenu({ model }: { model: Screen }) {
  return (
    <details className="relative">
      <summary
        aria-label={message(model.language, "language")}
        className="flex size-9 cursor-pointer list-none items-center justify-center rounded-md hover:bg-accent focus-visible:outline-2 focus-visible:outline-ring"
      >
        <svg
          aria-hidden="true"
          width="20"
          height="20"
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
        >
          <path d="m5 8 6 6m-7 0 6-6 2-3H2m5-3h1m8 12 3 7m-6 0 3-7m-2 4h4" />
        </svg>
      </summary>
      <nav
        aria-label={message(model.language, "language")}
        className="absolute right-0 z-10 mt-2 grid max-h-80 w-52 gap-1 overflow-auto rounded-md border bg-popover p-2 text-popover-foreground shadow-md"
      >
        {Object.keys(catalogs).map((code) => (
          <a
            key={code}
            href={href(model.path, model, code as Locale)}
            aria-current={code === model.language ? "page" : undefined}
            className="rounded-sm px-2 py-1.5 text-sm hover:bg-accent aria-[current=page]:bg-accent"
          >
            {LOCALE_LABELS[code as Locale]}
          </a>
        ))}
      </nav>
    </details>
  );
}
function Navigation({ model }: { model: Screen }) {
  const m = (key: keyof Messages) => message(model.language, key);
  return (
    <div className="grid gap-3 text-center text-sm">
      {model.path === "/sign-in" || model.path === "/" ? (
        <p>
          {m("noAccount")}{" "}
          <a className="underline underline-offset-4" href={href("/sign-up", model)}>
            {m("signUp")}
          </a>
        </p>
      ) : (
        <a className="underline underline-offset-4" href={href("/sign-in", model)}>
          {m("signIn")}
        </a>
      )}
      {model.path !== "/sign-up" && (
        <div className="flex flex-wrap justify-center gap-x-4 gap-y-2 text-muted-foreground">
          <a className="underline underline-offset-4" href={href("/forgot-password", model)}>
            {m("reset")}
          </a>
          <a className="underline underline-offset-4" href={href("/verify", model)}>
            {m("verify")}
          </a>
        </div>
      )}
    </div>
  );
}
function KurrierLayout({ model, children }: { model: Screen; children: ReactNode }) {
  return (
    <div className="bg-muted flex min-h-svh flex-col items-center justify-center gap-6 p-6 md:p-10">
      <div className="flex w-full max-w-sm flex-col gap-6">
        <header className="flex items-center justify-between gap-3">
          <a
            href={model.presentation.links.home}
            className="flex min-w-0 items-center gap-2 font-medium"
          >
            <KurrierLogo size={56} aria-hidden="true" />
            <span className="truncate text-3xl font-medium">{model.presentation.brand.name}</span>
          </a>
          <LanguageMenu model={model} />
        </header>
        {children}
        <footer className="text-muted-foreground flex justify-center gap-4 text-xs">
          <a href={model.presentation.links.privacy} className="underline underline-offset-4">
            {message(model.language, "privacy")}
          </a>
          <a href={model.presentation.links.terms} className="underline underline-offset-4">
            {message(model.language, "terms")}
          </a>
        </footer>
      </div>
    </div>
  );
}
export function renderPage(model: Screen) {
  const m = (key: keyof Messages) => message(model.language, key);
  return (
    "<!doctype html>" +
    renderToStaticMarkup(
      <html
        lang={model.language}
        data-theme={model.theme}
        data-mode={model.mode}
        className={model.mode === "dark" ? "dark" : undefined}
      >
        {/* biome-ignore lint/style/noHeadElement: Express renders a complete HTML document. */}
        <head>
          <meta charSet="utf-8" />
          <meta name="viewport" content="width=device-width,initial-scale=1" />
          <title>{`${m(model.title)} · ${model.presentation.brand.name}`}</title>
          <link rel="stylesheet" href="/style.css" />
          <script src="/appearance.js" />
        </head>
        <body className="bg-background text-foreground font-sans antialiased">
          <KurrierLayout model={model}>
            <Card>
              <CardHeader className="text-center">
                <CardTitle>
                  <h1 className="text-xl">{m(model.title)}</h1>
                </CardTitle>
              </CardHeader>
              <CardContent className="grid gap-6">
                {model.error && (
                  <p role="alert" className="text-destructive text-sm">
                    {m(model.error)}
                  </p>
                )}
                {model.help?.map((key) => (
                  <p key={key} className="text-muted-foreground text-sm">
                    {m(key)}
                  </p>
                ))}
                {model.notice && <output className="text-sm">{m(model.notice)}</output>}
                {model.account && (
                  <>
                    <p className="break-all">{model.account.email}</p>
                    <dl className="text-sm">
                      <dt className="font-medium">{m("accountId")}</dt>
                      <dd className="break-all">{model.account.id}</dd>
                    </dl>
                  </>
                )}
                {model.consent && (
                  <>
                    <div className="grid gap-1 text-sm">
                      <p className="break-words font-medium">
                        {message(model.language, "consent", {
                          client: model.consent.client,
                        })}
                      </p>
                      <p className="break-all text-muted-foreground">
                        {message(model.language, "consentDestination", {
                          destination: model.consent.destination,
                        })}
                      </p>
                    </div>
                    <ul
                      aria-label={m("consentPermissions")}
                      className="divide-y rounded-lg border text-sm"
                    >
                      {consentPermissions
                        .filter(({ scope }) => model.consent?.scopes.includes(scope))
                        .map(({ scope, title, description }) => (
                          <li key={scope} className="grid gap-1 p-4">
                            <p className="font-medium">{m(title)}</p>
                            <p className="text-muted-foreground">{m(description)}</p>
                          </li>
                        ))}
                    </ul>
                    <p className="text-muted-foreground text-sm">{m("consentBoundary")}</p>
                  </>
                )}
                {model.forms.map((form) => (
                  <AuthForm
                    key={[form.action, form.hidden?.provider, form.hidden?.accept].join(":")}
                    form={form}
                    language={model.language}
                  />
                ))}
                {model.continueSignIn && (
                  <a className="underline underline-offset-4" href={href("/sign-in", model)}>
                    {m("continue")}
                  </a>
                )}
                <Navigation model={model} />
              </CardContent>
            </Card>
          </KurrierLayout>
          {model.forms.some((form) => form.provider) && <script src="/provider.js" defer />}
        </body>
      </html>,
    )
  );
}
