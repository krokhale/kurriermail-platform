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

    // An engine outage can leave an old grant and a removal in backoff while the
    // person rejoins. Rejoin must not erase the immutable removal barrier or
    // make either old grants or old device secrets usable again.
    await services.assignAccess(owner, workspaceId, {
      kind: "grant.replace",
      userId: bob,
      accountId: account.resource.id,
      read: true,
      modify: true,
      sendAsAddressIds: [],
    });
    await drain();
    const [bobRecord] = await db.select().from(users).where(eq(users.id, bob));
    assert(bobRecord.enginePrincipalId);
    const prepared = engine.management.credentials.prepare();
    const credential = await engine.management.credentials.create(
      tenantId,
      prepared.externalKey,
      {
        principalId: bobRecord.enginePrincipalId,
        label: "Synthetic pre-removal device",
        protocols: ["imap"],
        secret: prepared.secret,
      },
      prepared.operationId,
    );
    await services.assignAccess(owner, workspaceId, {
      kind: "grant.replace",
      userId: bob,
      accountId: account.resource.id,
      read: true,
      modify: true,
      sendAsAddressIds: [],
    });
    const [oldGrant] = await db
      .select()
      .from(engineOperations)
      .where(
        and(eq(engineOperations.workspaceId, workspaceId), eq(engineOperations.status, "pending")),
      )
      .orderBy(engineOperations.sequence)
      .limit(1);
    assert(oldGrant);
    await db
      .update(engineOperations)
      .set({ status: "failed", nextAttemptAt: new Date(Date.now() + 3600000) })
      .where(eq(engineOperations.id, oldGrant.id));
    await services.removeMember(owner, workspaceId, bob);
    const [removal] = await db
      .select()
      .from(engineOperations)
      .where(
        and(eq(engineOperations.workspaceId, workspaceId), eq(engineOperations.status, "pending")),
      )
      .orderBy(engineOperations.sequence)
      .limit(1);
    assert(
      removal &&
        typeof removal.intent === "object" &&
        removal.intent &&
        "kind" in removal.intent &&
        removal.intent.kind === "member.remove",
    );
    await db
      .update(engineOperations)
      .set({ status: "failed", nextAttemptAt: new Date(Date.now() + 3600000) })
      .where(eq(engineOperations.id, removal.id));
    const queuedRejoin = await services.invite(owner, workspaceId, {
      email: `bob-${suffix}@example.invalid`,
      role: "member",
    });
    await services.acceptInvitation(bob, queuedRejoin);
    const waiting = await services.membership(bob, workspaceId);
    assert.equal(
      waiting.member.engineGeneration,
      null,
      "Rejoined product user cannot delegate engine data until the removal barrier and new generation are acknowledged",
    );
    assert(
      await reconcileWorkspace(workspaceId),
      "Obsolete delayed grant retires without restoring rights",
    );
    const [superseded] = await db
      .select()
      .from(engineOperations)
      .where(eq(engineOperations.id, oldGrant.id));
    assert.equal(superseded.status, "superseded");
    assert.equal(
      await reconcileWorkspace(workspaceId),
      false,
      "Backed-off removal cannot be skipped by a later rejoin",
    );
    await db
      .update(engineOperations)
      .set({ nextAttemptAt: new Date(0) })
      .where(eq(engineOperations.id, removal.id));
    await drain();
    assert(
      !(await engine.mail.session(actor("bob"))).accounts[account.resource.id],
      "Outage plus queued rejoin restores no stale mailbox grant",
    );
    const credentials = await engine.management.credentials.list(tenantId);
    assert.equal(
      credentials.list.find((c) => c.id === credential.resource.id)?.active,
      false,
      "Pre-removal device credential remains revoked after queued rejoin",
    );
    const ready = await services.membership(bob, workspaceId);
    assert.equal(ready.member.engineGeneration, ready.member.generation);
    assert((await engine.mail.session(actor("owner"))).accounts[account.resource.id]);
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
