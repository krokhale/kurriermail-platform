import { randomUUID } from "node:crypto";
import { redirect } from "next/navigation";
import { Suspense } from "react";
import { z } from "zod";
import { AccountForm, AddressForm, GrantForm } from "@/components/hosting";
import { currentUser } from "@/lib/helpers/auth/session";
import { engineClient } from "@/lib/helpers/engine/client";
import { workspaceServices } from "@/lib/helpers/workspaces";
import { getDictionary } from "@/lib/i18n/dictionaries";

const accountSchema = z.object({ id: z.uuid(), displayName: z.string() });
const addressSchema = z.object({ id: z.uuid(), accountId: z.uuid(), email: z.email() });
async function Hosting({ params }: PageProps<"/[lang]/w/[workspaceId]/dashboard/kurrier-mail">) {
  const user = await currentUser();
  if (!user) redirect("/en/auth/sign-in");
  const { workspaceId } = await params;
  const services = workspaceServices();
  const context = await services.membership(user.id, workspaceId);
  const dictionary = await getDictionary();
  const text = dictionary.hosting;
  if (context.member.role === "member")
    return (
      <section className="p-8">
        <h1 className="text-2xl font-semibold">{text.title}</h1>
        <p className="mt-4">{dictionary.common.forbidden}</p>
      </section>
    );
  if (context.workspace.subscription !== "active")
    return (
      <section className="p-8">
        <h1 className="text-2xl font-semibold">{text.title}</h1>
        <p className="mt-4">{dictionary.workspace.subscriptionRequired}</p>
      </section>
    );
  if (!context.workspace.engineTenantId)
    return (
      <section className="p-8">
        <h1 className="text-2xl font-semibold">{text.title}</h1>
        <p className="mt-4">{dictionary.workspace.syncPending}</p>
      </section>
    );
  const engine = await engineClient();
  const tenant = context.workspace.engineTenantId;
  const [accountPage, addressPage, members] = await Promise.all([
    engine.management.accounts.list(tenant),
    engine.management.addresses.list(tenant),
    services.members(user.id, workspaceId),
  ]);
  const pending = await services.pendingOperations(user.id, workspaceId);
  const accounts = z.array(accountSchema).parse(accountPage.list);
  const addresses = z.array(addressSchema).parse(addressPage.list);
  return (
    <section className="p-6 md:p-8">
      <h1 className="text-2xl font-semibold">{text.title}</h1>
      <p className="mt-2 text-muted-foreground">{text.description}</p>
      <p className="mt-4 rounded-lg border p-4 text-sm text-muted-foreground">
        {text.providerPending}
      </p>
      {pending > 0 && (
        <p role="status" className="mt-4 text-sm text-muted-foreground">
          {dictionary.members.reconciliation}
        </p>
      )}
      <div className="mt-8 grid gap-8 lg:grid-cols-2">
        <div>
          <h2 className="mb-4 text-lg font-semibold">{text.accounts}</h2>
          <ul className="mb-6 divide-y">
            {accounts.map((account) => (
              <li className="py-3" key={account.id}>
                {account.displayName}
              </li>
            ))}
          </ul>
          <AccountForm workspaceId={workspaceId} externalKey={randomUUID()} dictionary={text} />
        </div>
        <div>
          <h2 className="mb-4 text-lg font-semibold">{text.addresses}</h2>
          <ul className="mb-6 divide-y">
            {addresses.map((address) => (
              <li className="py-3 text-sm" key={address.id}>
                {address.email}
              </li>
            ))}
          </ul>
          {accounts.length > 0 && (
            <AddressForm
              workspaceId={workspaceId}
              externalKey={randomUUID()}
              accounts={accounts}
              dictionary={text}
            />
          )}
        </div>
      </div>
      <h2 className="mt-12 text-lg font-semibold">{text.assign}</h2>
      <p className="mt-2 text-sm text-muted-foreground">{text.grantNotice}</p>
      <div className="mt-6 grid gap-6 lg:grid-cols-2">
        {accounts.map((account) => (
          <section className="rounded-lg border p-5" key={account.id}>
            <h3 className="mb-4 font-semibold">{account.displayName}</h3>
            <GrantForm
              workspaceId={workspaceId}
              accountId={account.id}
              members={members
                .filter((member) => member.enginePrincipalId)
                .map((member) => ({ id: member.id, name: member.name }))}
              addresses={addresses.filter((address) => address.accountId === account.id)}
              dictionary={text}
            />
          </section>
        ))}
      </div>
    </section>
  );
}
export default function Page(props: PageProps<"/[lang]/w/[workspaceId]/dashboard/kurrier-mail">) {
  return (
    <Suspense fallback={<div aria-busy="true" />}>
      <Hosting {...props} />
    </Suspense>
  );
}
