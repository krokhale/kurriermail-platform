import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import test from "node:test";
import { createDatabase } from "@kurrier/db";
import { users } from "@kurrier/db/schema";
import { and, eq, inArray } from "drizzle-orm";
import {
  createWorkspaces,
  engineOperations,
  WorkspaceError,
  workspaceMembers,
  workspaces,
} from "../src/index";

test("real product persistence enforces workspace scope, one-use invitations, role bounds and durable revocation", async () => {
  const url = process.env.KURRIER_PRODUCT_DATABASE_URL;
  assert(
    url && new URL(url).pathname === "/kurriermail_product_test",
    "Run only against the owned test database",
  );
  const runtime = createDatabase(url);
  const db = runtime.db;
  const service = createWorkspaces(db);
  const suffix = randomUUID();
  const inserted: string[] = [];
  const created: string[] = [];
  try {
    for (const name of ["owner", "alice", "foreign", "viewer"]) {
      const [user] = await db
        .insert(users)
        .values({
          authIssuer: "https://synthetic.example.invalid/api/auth",
          authSubject: `${name}-${suffix}`,
          email: `${name}-${suffix}@example.invalid`,
          name,
        })
        .returning();
      inserted.push(user.id);
    }
    const [owner, alice, foreign, viewer] = inserted;
    const workspace = await service.create(owner, "Acme");
    created.push(workspace.id);
    const other = await service.create(foreign, "Other");
    created.push(other.id);
    await assert.rejects(
      service.members(foreign, workspace.id),
      (error) => error instanceof WorkspaceError && error.code === "forbidden",
    );
    const token = await service.invite(owner, workspace.id, {
      email: `alice-${suffix}@example.invalid`,
      role: "admin",
    });
    await assert.rejects(service.acceptInvitation(foreign, token));
    assert.equal(await service.acceptInvitation(alice, token), workspace.id);
    await assert.rejects(service.acceptInvitation(alice, token));
    assert.equal((await service.membership(alice, workspace.id)).member.role, "admin");
    await assert.rejects(
      service.invite(alice, workspace.id, {
        email: `viewer-${suffix}@example.invalid`,
        role: "admin",
      }),
    );
    const viewerToken = await service.invite(alice, workspace.id, {
      email: `viewer-${suffix}@example.invalid`,
      role: "member",
    });
    const attempts = await Promise.allSettled([
      service.acceptInvitation(viewer, viewerToken),
      service.acceptInvitation(viewer, viewerToken),
    ]);
    assert.equal(attempts.filter((attempt) => attempt.status === "fulfilled").length, 1);
    await assert.rejects(
      service.invite(viewer, workspace.id, {
        email: `third-${suffix}@example.invalid`,
        role: "member",
      }),
    );
    await assert.rejects(service.removeMember(alice, workspace.id, owner));
    await service.removeMember(owner, workspace.id, alice);
    await assert.rejects(service.membership(alice, workspace.id));
    const pending = await db
      .select()
      .from(engineOperations)
      .where(eq(engineOperations.workspaceId, workspace.id));
    assert(
      pending.some(
        (operation) =>
          typeof operation.intent === "object" &&
          operation.intent !== null &&
          "userId" in operation.intent &&
          operation.intent.userId === alice,
      ),
    );
    // Reinviting an inactive former admin as a member must not restore the old role.
    const reinvite = await service.invite(owner, workspace.id, {
      email: `alice-${suffix}@example.invalid`,
      role: "member",
    });
    await service.acceptInvitation(alice, reinvite);
    assert.equal((await service.membership(alice, workspace.id)).member.role, "member");
    const [retainedOwner] = await db
      .select()
      .from(workspaceMembers)
      .where(
        and(eq(workspaceMembers.workspaceId, workspace.id), eq(workspaceMembers.userId, owner)),
      );
    assert.equal(retainedOwner.role, "owner");
    assert.equal(retainedOwner.active, true);
    assert.equal((await service.list(foreign)).length, 1);
  } finally {
    if (created.length) await db.delete(workspaces).where(inArray(workspaces.id, created));
    if (inserted.length) await db.delete(users).where(inArray(users.id, inserted));
    await runtime.close();
  }
});
