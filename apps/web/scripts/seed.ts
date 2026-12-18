import { createHash } from "node:crypto";
import { users } from "@kurrier/db/schema";
import { engineOperations, workspaceMembers, workspaces } from "@kurrier/workspaces";
import { and, eq } from "drizzle-orm";
import { closeProductDatabase, productDatabase } from "../lib/helpers/database";
import { engineClient } from "../lib/helpers/engine/client";
import { reconcileWorkspace } from "../lib/helpers/engine/reconcile";

const db = productDatabase();
const key = (value: string) => createHash("sha256").update(value).digest("hex");
const [record] = await db
  .select({ workspace: workspaces, user: users })
  .from(workspaces)
  .innerJoin(workspaceMembers, eq(workspaceMembers.workspaceId, workspaces.id))
  .innerJoin(users, eq(users.id, workspaceMembers.userId))
  .where(and(eq(workspaces.name, "Acme Development"), eq(workspaceMembers.role, "owner")))
  .limit(1);
if (
  !record?.user.email.startsWith("alice.dev.") ||
  !record.user.email.endsWith("@example.invalid") ||
  record.user.authIssuer !== "http://127.0.0.1:4120/api/auth"
)
  throw Error("Create the synthetic Alice/Acme Development workspace before seeding");
await db.transaction(async (tx) => {
  await tx
    .update(workspaces)
    .set({ subscription: "active" })
    .where(eq(workspaces.id, record.workspace.id));
  await tx
    .insert(engineOperations)
    .values({ workspaceId: record.workspace.id, intent: { kind: "workspace.sync" } });
});
for (let index = 0; index < 10; index++)
  if (!(await reconcileWorkspace(record.workspace.id))) break;
const [workspace] = await db
  .select()
  .from(workspaces)
  .where(eq(workspaces.id, record.workspace.id));
const [user] = await db.select().from(users).where(eq(users.id, record.user.id));
if (!workspace.engineTenantId || !user.enginePrincipalId)
  throw Error("Engine membership is not reconciled");
const engine = await engineClient();
for (const [name, local] of [
  ["Alice", "alice"],
  ["Support", "support"],
]) {
  const externalKey = `development-${local}-${workspace.id}`;
  const account = await engine.management.accounts.upsert(
    workspace.engineTenantId,
    externalKey,
    { displayName: name, active: true },
    key(`${externalKey}:create`),
  );
  const email = `${local}@acme-${workspace.id.slice(0, 8)}.example.invalid`;
  const address = await engine.management.addresses.upsert(
    workspace.engineTenantId,
    externalKey,
    { accountId: account.resource.id, email, active: true },
    key(`${externalKey}:address`),
  );
  await engine.management.access.replace(
    workspace.engineTenantId,
    account.resource.id,
    user.enginePrincipalId,
    { read: true, modify: true, sendAsAddressIds: [address.resource.id] },
    key(`${externalKey}:${user.id}:grant`),
  );
}
console.log(
  "Synthetic development eligibility, Alice/Support accounts and explicit owner grants are ready. No live billing or mail delivery occurred.",
);
await closeProductDatabase();
