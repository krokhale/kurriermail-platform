import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import test from "node:test";
import { users } from "@kurrier/db/schema";
import {
  createWorkspaces,
  engineOperations,
  workspaceMembers,
  workspaces,
} from "@kurrier/workspaces";
import { and, eq, inArray } from "drizzle-orm";
import { closeProductDatabase, productDatabase } from "../lib/helpers/database";
import { engineClient } from "../lib/helpers/engine/client";
import { reconcileWorkspace } from "../lib/helpers/engine/reconcile";

test("real product outbox projects current membership, records grant actor and does not restore removed grants on reinvite", async () => {
  assert(process.env.KURRIER_PRODUCT_DATABASE_URL);
  assert.equal(
    new URL(process.env.KURRIER_PRODUCT_DATABASE_URL).pathname,
    "/kurriermail_product_test",
  );
  const db = productDatabase();
  const services = createWorkspaces(db);
  const engine = await engineClient();
  const suffix = randomUUID();
  const inserted: string[] = [];
  let workspaceId: string | undefined;
  let tenantId: string | undefined;
  const drain = async () => {
    assert(workspaceId);
    for (let attempt = 0; attempt < 10; attempt++)
      if (!(await reconcileWorkspace(workspaceId))) break;
  };
  try {
    for (const name of ["owner", "bob"]) {
      const [user] = await db
        .insert(users)
        .values({
          authIssuer: "http://127.0.0.1:4120/api/auth",
          authSubject: `${name}-${suffix}`,
          email: `${name}-${suffix}@example.invalid`,
          name,
        })
        .returning();
      inserted.push(user.id);
    }
    const [owner, bob] = inserted;
    const workspace = await services.create(owner, `Operation test ${suffix}`);
    workspaceId = workspace.id;
    await db
      .update(workspaces)
      .set({ subscription: "active" })
      .where(eq(workspaces.id, workspaceId));
    await drain();
    const [mapped] = await db.select().from(workspaces).where(eq(workspaces.id, workspaceId));
    assert(mapped.engineTenantId);
    tenantId = mapped.engineTenantId;
    assert(tenantId);
    const token = await services.invite(owner, workspaceId, {
      email: `bob-${suffix}@example.invalid`,
      role: "member",
    });
    await services.acceptInvitation(bob, token);
    await drain();
    const account = await engine.management.accounts.upsert(
      tenantId,
      suffix,
      { displayName: "Shared", active: true },
      randomUUID(),
    );
    const actor = (name: string) => {
      assert(tenantId);
      return {
        authIssuer: "http://127.0.0.1:4120/api/auth",
        authSubject: `${name}-${suffix}`,
        tenantId,
      };
    };
    assert.equal(
      Object.keys((await engine.mail.session(actor("owner"))).accounts).length,
      0,
      "Workspace administration grants no mail access",
    );
    for (const userId of [owner, bob])
      await services.assignAccess(owner, workspaceId, {
        kind: "grant.replace",
        userId,
        accountId: account.resource.id,
        read: true,
        modify: true,
        sendAsAddressIds: [],
      });
    await drain();
    assert((await engine.mail.session(actor("owner"))).accounts[account.resource.id]);
    assert((await engine.mail.session(actor("bob"))).accounts[account.resource.id]);
    const operations = await db
      .select()
      .from(engineOperations)
      .where(eq(engineOperations.workspaceId, workspaceId));
    assert(
      operations
        .filter(
          (operation) =>
            operation.intent &&
            typeof operation.intent === "object" &&
            "kind" in operation.intent &&
            operation.intent.kind === "grant.replace",
        )
        .every((operation) => operation.actorId === owner && operation.status === "succeeded"),
    );
    await services.removeMember(owner, workspaceId, bob);
    await drain();
    await assert.rejects(engine.mail.session(actor("bob")));
    assert((await engine.mail.session(actor("owner"))).accounts[account.resource.id]);
    const rejoin = await services.invite(owner, workspaceId, {
      email: `bob-${suffix}@example.invalid`,
      role: "member",
    });
    await services.acceptInvitation(bob, rejoin);
    await drain();
    assert(
      !(await engine.mail.session(actor("bob"))).accounts[account.resource.id],
      "Reinvitation requires explicit fresh mail grants",
    );
    const [retained] = await db
      .select()
      .from(workspaceMembers)
      .where(
        and(eq(workspaceMembers.workspaceId, workspaceId), eq(workspaceMembers.userId, owner)),
      );
    assert(retained.active);
  } finally {
    if (tenantId && workspaceId)
      await engine.management.tenants.upsert(
        workspaceId,
        { displayName: `Operation test ${suffix}`, active: false },
        randomUUID(),
      );
    if (workspaceId) await db.delete(workspaces).where(eq(workspaces.id, workspaceId));
    if (inserted.length) await db.delete(users).where(inArray(users.id, inserted));
    await closeProductDatabase();
  }
});
