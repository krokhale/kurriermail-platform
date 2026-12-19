import { Card, CardContent, CardHeader, CardTitle, KurrierLogo } from "@kurrier/ui";
import Link from "next/link";
import { redirect } from "next/navigation";
import { Suspense } from "react";
import { WorkspaceForm } from "@/components/workspace-form";
import { currentUser } from "@/lib/helpers/auth/session";
import { workspaceServices } from "@/lib/helpers/workspaces";
import { getDictionary } from "@/lib/i18n/dictionaries";

async function Workspaces() {
  const user = await currentUser();
  if (!user) redirect("/en/auth/sign-in");
  const dictionary = await getDictionary();
  const memberships = await workspaceServices().list(user.id);
  return (
    <main className="mx-auto max-w-4xl p-6 md:p-12">
      <header className="mb-10 flex items-center gap-3">
        <KurrierLogo size={40} aria-hidden />
        <span className="font-semibold">{dictionary.brand}</span>
      </header>
      <h1 className="text-2xl font-semibold">{dictionary.workspace.title}</h1>
      <p className="mt-2 text-muted-foreground">{dictionary.workspace.empty}</p>
      <div className="mt-8 grid gap-4 sm:grid-cols-2">
        {memberships.map(({ workspace }) => (
          <Link key={workspace.id} href={`/en/w/${workspace.id}/dashboard`}>
            <Card className="h-full">
              <CardHeader>
                <CardTitle>{workspace.name}</CardTitle>
              </CardHeader>
              <CardContent className="text-sm text-muted-foreground">
                {dictionary.workspace[workspace.subscription]} · {dictionary.workspace.select}
              </CardContent>
            </Card>
          </Link>
        ))}
      </div>
      <section className="mt-8 max-w-md">
        <WorkspaceForm dictionary={dictionary.workspace} />
      </section>
    </main>
  );
}
export default function Page() {
  return (
    <Suspense fallback={<main className="p-8" aria-busy="true" />}>
      <Workspaces />
    </Suspense>
  );
}
