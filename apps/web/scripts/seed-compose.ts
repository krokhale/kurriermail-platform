import { readFile } from "node:fs/promises";
import { users } from "@kurrier/db/schema";
import { workspaceMembers, workspaces } from "@kurrier/workspaces";
import { and, eq } from "drizzle-orm";
import { closeProductDatabase, productDatabase } from "../lib/helpers/database";
import { engineClient } from "../lib/helpers/engine/client";
import { reconcileWorkspace } from "../lib/helpers/engine/reconcile";
import { workspaceServices } from "../lib/helpers/workspaces";
const db = productDatabase();
try {
  if (
    new URL(process.env.KURRIER_PRODUCT_DATABASE_URL ?? "").pathname !== "/kurriermail_product_dev"
  )
    throw Error("Development database required");
  const fixture = JSON.parse(
    await readFile(new URL("../../../local/bob-browser-fixture.json", import.meta.url), "utf8"),
  );
  if (
    typeof fixture.email !== "string" ||
    !/^bob\.dev\.[0-9]+@example\.invalid$/.test(fixture.email)
  )
    throw Error("Named synthetic Bob fixture required");
  const [owner] = await db
    .select({ workspace: workspaces, user: users })
    .from(workspaces)
    .innerJoin(workspaceMembers, eq(workspaceMembers.workspaceId, workspaces.id))
    .innerJoin(users, eq(users.id, workspaceMembers.userId))
    .where(
      and(
        eq(workspaces.name, "Acme Development"),
        eq(workspaceMembers.role, "owner"),
        eq(workspaceMembers.active, true),
      ),
    )
    .limit(1);
  if (
    !owner?.workspace.engineTenantId ||
    !/^alice\.dev\.[0-9]+@example\.invalid$/.test(owner.user.email) ||
    owner.workspace.subscription !== "active"
  )
    throw Error("Named synthetic owner/workspace required");
  const [bob] = await db
    .select({ user: users, member: workspaceMembers })
    .from(workspaceMembers)
    .innerJoin(users, eq(users.id, workspaceMembers.userId))
    .where(
      and(
        eq(workspaceMembers.workspaceId, owner.workspace.id),
        eq(users.email, fixture.email),
        eq(workspaceMembers.active, true),
      ),
    )
    .limit(1);
  if (!bob || bob.member.generation !== bob.member.engineGeneration)
    throw Error("Synthetic member must have joined and synchronized");
  const engine = await engineClient();
  const accounts = await engine.management.accounts.list(owner.workspace.engineTenantId);
  const account = accounts.list.find((item) => item.displayName === "Support");
  if (!account) throw Error("Synthetic Support account required");
  const addresses = await engine.management.addresses.list(owner.workspace.engineTenantId);
  const address = addresses.list.find(
    (item) =>
      item.accountId === account.id &&
      item.email === `support@acme-${owner.workspace.id.slice(0, 8)}.example.invalid`,
  );
  if (!address) throw Error("Synthetic Support address required");
  await workspaceServices().assignAccess(owner.user.id, owner.workspace.id, {
    kind: "grant.replace",
    userId: bob.user.id,
    accountId: account.id,
    read: true,
    modify: true,
    sendAsAddressIds: [address.id],
  });
  for (let attempt = 0; attempt < 10; attempt++)
    if (!(await reconcileWorkspace(owner.workspace.id))) break;
  console.log(
    "Synthetic Bob now has explicit Support Send-as access through the product operation queue. Only local workspace delivery is enabled.",
  );
} finally {
  await closeProductDatabase();
}
