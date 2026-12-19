import "server-only";
import { createHash } from "node:crypto";
import { users } from "@kurrier/db/schema";
import { EngineError } from "@kurrier/engine";
import {
  engineOperations,
  operationIntentSchema,
  workspaceMembers,
  workspaces,
} from "@kurrier/workspaces";
import { and, eq, lte, or, sql } from "drizzle-orm";
import { productDatabase } from "../database";
import { engineClient } from "./client";

function stepKey(operation: string, step: string, input: unknown) {
  return createHash("sha256")
    .update(`${operation}:${step}:${JSON.stringify(input)}`)
    .digest("hex");
}
// One workspace row lock serializes product changes with current-state projection.
// Each remote step is idempotent; a crash rolls back local completion and safe
// replay repairs it. No mail or credential plaintext is projected here.
export async function reconcileWorkspace(workspaceId: string) {
  const db = productDatabase();
  let operationId: string | undefined;
  try {
    return await db.transaction(async (tx) => {
      const [workspace] = await tx
        .select()
        .from(workspaces)
        .where(eq(workspaces.id, workspaceId))
        .for("update");
      if (!workspace) return false;
      const [operation] = await tx
        .select()
        .from(engineOperations)
        .where(
          and(
            eq(engineOperations.workspaceId, workspaceId),
            or(eq(engineOperations.status, "pending"), eq(engineOperations.status, "failed")),
          ),
        )
        .orderBy(engineOperations.sequence)
        .limit(1)
        .for("update");
      if (!operation) return false;
      operationId = operation.id;
      const intent = operationIntentSchema.parse(operation.intent);
      const [targetMember] =
        intent.kind === "workspace.sync"
          ? []
          : await tx
              .select()
              .from(workspaceMembers)
              .where(
                and(
                  eq(workspaceMembers.workspaceId, workspace.id),
                  eq(workspaceMembers.userId, intent.userId),
                ),
              )
              .limit(1);
      if (
        intent.kind !== "workspace.sync" &&
        intent.kind !== "member.remove" &&
        (!targetMember || targetMember.generation !== operation.memberGeneration)
      ) {
        await tx
          .update(engineOperations)
          .set({ status: "superseded", lastCode: "membershipChanged" })
          .where(eq(engineOperations.id, operation.id));
        return true;
      }
      // Obsolete lifetime intents can be retired without remote work even during
      // backoff. A live delayed head remains a barrier to later activation.
      if (operation.nextAttemptAt > new Date()) return false;
      const engine = await engineClient();
      const tenantInput = {
        displayName: workspace.name,
        active: workspace.subscription === "active",
      };
      const tenant = await engine.management.tenants.upsert(
        workspace.id,
        tenantInput,
        stepKey(operation.id, "tenant", tenantInput),
      );
      await tx
        .update(workspaces)
        .set({ engineTenantId: tenant.resource.id })
        .where(eq(workspaces.id, workspace.id));
      if (
        intent.kind === "member.sync" ||
        intent.kind === "member.remove" ||
        intent.kind === "grant.replace"
      ) {
        const [user] = await tx.select().from(users).where(eq(users.id, intent.userId)).limit(1);
        if (!user) throw Error("Reconciliation identity unavailable");
        const principalInput = {
          authIssuer: user.authIssuer,
          authSubject: user.authSubject,
          active: true,
        };
        const principal = await engine.management.principals.upsert(
          user.id,
          principalInput,
          stepKey(operation.id, "principal", principalInput),
        );
        await tx
          .update(users)
          .set({ enginePrincipalId: principal.resource.id })
          .where(eq(users.id, user.id));
        const [member] = await tx
          .select()
          .from(workspaceMembers)
          .where(
            and(
              eq(workspaceMembers.workspaceId, workspace.id),
              eq(workspaceMembers.userId, user.id),
            ),
          )
          .limit(1);
        const active = intent.kind !== "member.remove" && Boolean(member?.active);
        await engine.management.members.set(
          tenant.resource.id,
          principal.resource.id,
          active,
          stepKey(operation.id, "membership", { active }),
        );
        if (intent.kind === "grant.replace") {
          const grant = active
            ? {
                read: intent.read,
                modify: intent.modify,
                sendAsAddressIds: intent.sendAsAddressIds,
              }
            : { read: false, modify: false, sendAsAddressIds: [] };
          await engine.management.access.replace(
            tenant.resource.id,
            intent.accountId,
            principal.resource.id,
            grant,
            stepKey(operation.id, "grant", grant),
          );
        } else if (!active) {
          let cursor: string | undefined;
          do {
            const page = await engine.management.accounts.list(tenant.resource.id, {
              limit: 100,
              cursor,
            });
            for (const account of page.list) {
              const revoke = { read: false, modify: false, sendAsAddressIds: [] };
              await engine.management.access.replace(
                tenant.resource.id,
                account.id,
                principal.resource.id,
                revoke,
                stepKey(operation.id, `revoke:${account.id}`, revoke),
              );
            }
            cursor = page.nextCursor ?? undefined;
          } while (cursor);
        }
        if (active && member)
          await tx
            .update(workspaceMembers)
            .set({ engineGeneration: member.generation })
            .where(
              and(
                eq(workspaceMembers.workspaceId, workspace.id),
                eq(workspaceMembers.userId, user.id),
              ),
            );
      }
      await tx
        .update(engineOperations)
        .set({ status: "succeeded", attempts: operation.attempts + 1, lastCode: null })
        .where(eq(engineOperations.id, operation.id));
      return true;
    });
  } catch (error) {
    // Failed local transaction left its intent pending. Delay only this workspace;
    // the operation remains visible and never masquerades as engine completion.
    const code = error instanceof EngineError ? error.code : "unavailable";
    if (operationId) {
      try {
        await db
          .update(engineOperations)
          .set({
            status: "failed",
            attempts: sql`${engineOperations.attempts}+1`,
            lastCode: code,
            nextAttemptAt: new Date(Date.now() + 5000),
          })
          .where(eq(engineOperations.id, operationId));
      } catch {
        console.warn("Engine reconciliation remains pending: product persistence unavailable.");
      }
    }
    return false;
  }
}
export async function reconcilePending() {
  const pending = await productDatabase()
    .selectDistinct({ workspaceId: engineOperations.workspaceId })
    .from(engineOperations)
    .where(
      and(
        or(eq(engineOperations.status, "pending"), eq(engineOperations.status, "failed")),
        lte(engineOperations.nextAttemptAt, new Date()),
      ),
    )
    .limit(20);
  let completed = 0;
  for (const operation of pending) if (await reconcileWorkspace(operation.workspaceId)) completed++;
  return completed;
}
