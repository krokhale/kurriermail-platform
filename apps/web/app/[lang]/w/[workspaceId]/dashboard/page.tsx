import { Card, CardContent, CardHeader, CardTitle } from "@kurrier/ui";
import Link from "next/link";
import { redirect } from "next/navigation";
import { Suspense } from "react";
import { currentUser } from "@/lib/helpers/auth/session";
import { workspaceServices } from "@/lib/helpers/workspaces";
import { getDictionary } from "@/lib/i18n/dictionaries";

async function Overview({ params }: PageProps<"/[lang]/w/[workspaceId]/dashboard">) {
  const user = await currentUser();
  if (!user) redirect("/en/auth/sign-in");
  const { workspaceId } = await params;
  const { workspace } = await workspaceServices().membership(user.id, workspaceId);
  const dictionary = await getDictionary();
  const base = `/en/w/${workspaceId}/dashboard`;
  return (
    <section className="p-6 md:p-8">
      <h1 className="text-2xl font-semibold">{dictionary.workspace.overview}</h1>
      <p className="mt-2 text-muted-foreground">{dictionary.workspace.description}</p>
      {workspace.subscription !== "active" && (
        <p className="mt-6 rounded-lg border p-4 text-sm">
          {dictionary.workspace.subscriptionRequired}
        </p>
      )}
      <div className="mt-8 grid gap-4 sm:grid-cols-2">
        <Link href={`${base}/kurrier-mail`}>
          <Card>
            <CardHeader>
              <CardTitle>{dictionary.navigation.kurrierMail}</CardTitle>
            </CardHeader>
            <CardContent className="text-muted-foreground">
              {dictionary.hosting.description}
            </CardContent>
          </Card>
        </Link>
        <Link href={`${base}/members`}>
          <Card>
            <CardHeader>
              <CardTitle>{dictionary.members.title}</CardTitle>
            </CardHeader>
            <CardContent className="text-muted-foreground">
              {dictionary.members.description}
            </CardContent>
          </Card>
        </Link>
      </div>
    </section>
  );
}
export default function Page(props: PageProps<"/[lang]/w/[workspaceId]/dashboard">) {
  return (
    <Suspense fallback={<div aria-busy="true" />}>
      <Overview {...props} />
    </Suspense>
  );
}
