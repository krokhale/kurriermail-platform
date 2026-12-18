import { Button } from "@kurrier/ui";
import Link from "next/link";
import { Suspense } from "react";
import { acceptInvitation } from "@/lib/actions/workspaces";
import { currentUser } from "@/lib/helpers/auth/session";
import { getDictionary } from "@/lib/i18n/dictionaries";
export const metadata = { referrer: "no-referrer", robots: { index: false, follow: false } };
async function Invitation({ params }: PageProps<"/[lang]/invitations/[token]">) {
  const user = await currentUser();
  const { token } = await params;
  const dictionary = await getDictionary();
  return (
    <main className="mx-auto max-w-lg p-8">
      <h1 className="text-2xl font-semibold">{dictionary.members.accept}</h1>
      {user ? (
        <form action={acceptInvitation.bind(null, token)} className="mt-6">
          <Button type="submit">{dictionary.members.accept}</Button>
        </form>
      ) : (
        <p className="mt-6">
          <Link className="text-primary underline" href="/en/auth/sign-in">
            {dictionary.home.signIn}
          </Link>
        </p>
      )}
    </main>
  );
}
export default function Page(props: PageProps<"/[lang]/invitations/[token]">) {
  return (
    <Suspense fallback={<div aria-busy="true" />}>
      <Invitation {...props} />
    </Suspense>
  );
}
