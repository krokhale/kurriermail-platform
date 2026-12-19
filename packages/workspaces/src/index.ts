import { createHash, randomBytes } from "node:crypto";
import type { Database } from "@kurrier/db";
import { users } from "@kurrier/db/schema";
import { and, eq, gt, sql } from "drizzle-orm";
import { z } from "zod";
import { engineOperations, workspaceInvitations, workspaceMembers, workspaces } from "./schema";

export * from "./schema";
export const operationIntentSchema = z.discriminatedUnion("kind", [
  z.object({ kind: z.literal("workspace.sync") }).strict(),
  z.object({ kind: z.literal("member.sync"), userId: z.uuid() }).strict(),
  z.object({ kind: z.literal("member.remove"), userId: z.uuid() }).strict(),
  z
    .object({
      kind: z.literal("grant.replace"),
      userId: z.uuid(),
      accountId: z.uuid(),
      read: z.boolean(),
      modify: z.boolean(),
      sendAsAddressIds: z.array(z.uuid()),
    })
    .strict()
    .refine((value) => !value.modify || value.read),
]);
export type OperationIntent = z.infer<typeof operationIntentSchema>;
export class WorkspaceError extends Error {
  constructor(readonly code: "forbidden" | "invalid" | "invitationUnavailable" | "ownerProtected") {
    super(code);
    this.name = "WorkspaceError";
  }
}
const tokenHash = (value: string) => createHash("sha256").update(value).digest("hex");
const nameSchema = z.string().trim().min(1).max(100);
const invitationSchema = z
  .object({
    email: z.email().transform((value) => value.toLowerCase()),
    role: z.enum(["admin", "member"]),
  })
  .strict();
type Transaction = Parameters<Parameters<Database["transaction"]>[0]>[0];
async function enqueue(
  tx: Transaction,
  workspaceId: string,
  intent: OperationIntent,
  actorId?: string,
  memberGeneration = 0,
) {
  await tx.insert(engineOperations).values({
    workspaceId,
    intent: operationIntentSchema.parse(intent),
    actorId,
    memberGeneration,
  });
}
async function membership(db: Database | Transaction, actorId: string, workspaceId: string) {
  const [row] = await db
    .select({ workspace: workspaces, member: workspaceMembers })
    .from(workspaceMembers)
    .innerJoin(workspaces, eq(workspaces.id, workspaceMembers.workspaceId))
    .where(
      and(
        eq(workspaceMembers.userId, z.uuid().parse(actorId)),
        eq(workspaceMembers.workspaceId, z.uuid().parse(workspaceId)),
        eq(workspaceMembers.active, true),
      ),
    )
    .limit(1);
  if (!row) throw new WorkspaceError("forbidden");
  return row;
}
function requireAdmin(role: "owner" | "admin" | "member") {
  if (role === "member") throw new WorkspaceError("forbidden");
}

export function createWorkspaces(db: Database) {
  return {
    membership: (actor: string, workspace: string) => membership(db, actor, workspace),
    async list(actor: string) {
      return db
        .select({ workspace: workspaces, role: workspaceMembers.role })
        .from(workspaceMembers)
        .innerJoin(workspaces, eq(workspaces.id, workspaceMembers.workspaceId))
        .where(
          and(
            eq(workspaceMembers.userId, z.uuid().parse(actor)),
            eq(workspaceMembers.active, true),
          ),
        )
        .orderBy(workspaces.createdAt);
    },
    async create(actor: string, input: unknown) {
      const name = nameSchema.safeParse(input);
      if (!name.success) throw new WorkspaceError("invalid");
      return db.transaction(async (tx) => {
        const [workspace] = await tx.insert(workspaces).values({ name: name.data }).returning();
        if (!workspace) throw Error("Workspace creation failed");
        await tx
          .insert(workspaceMembers)
          .values({ workspaceId: workspace.id, userId: z.uuid().parse(actor), role: "owner" });
        await enqueue(tx, workspace.id, { kind: "workspace.sync" }, actor);
        await enqueue(tx, workspace.id, { kind: "member.sync", userId: actor }, actor);
        return workspace;
      });
    },
    async members(actor: string, workspace: string) {
      await membership(db, actor, workspace);
      return db
        .select({
          id: users.id,
          name: users.name,
          email: users.email,
          role: workspaceMembers.role,
          active: workspaceMembers.active,
          enginePrincipalId: users.enginePrincipalId,
        })
        .from(workspaceMembers)
        .innerJoin(users, eq(users.id, workspaceMembers.userId))
        .where(and(eq(workspaceMembers.workspaceId, workspace), eq(workspaceMembers.active, true)))
        .orderBy(workspaceMembers.createdAt);
    },
    async invitations(actor: string, workspace: string) {
      const context = await membership(db, actor, workspace);
      requireAdmin(context.member.role);
      return db
        .select({
          id: workspaceInvitations.id,
          email: workspaceInvitations.email,
          role: workspaceInvitations.role,
          expiresAt: workspaceInvitations.expiresAt,
        })
        .from(workspaceInvitations)
        .where(
          and(
            eq(workspaceInvitations.workspaceId, workspace),
            eq(workspaceInvitations.status, "pending"),
            gt(workspaceInvitations.expiresAt, new Date()),
          ),
        );
    },
    async invite(actor: string, workspace: string, input: unknown) {
      const parsed = invitationSchema.safeParse(input);
      if (!parsed.success) throw new WorkspaceError("invalid");
      const token = randomBytes(32).toString("base64url");
      await db.transaction(async (tx) => {
        await tx
          .select()
          .from(workspaces)
          .where(eq(workspaces.id, z.uuid().parse(workspace)))
          .for("update");
        const context = await membership(tx, actor, workspace);
        requireAdmin(context.member.role);
        if (parsed.data.role === "admin" && context.member.role !== "owner")
          throw new WorkspaceError("forbidden");
        const [existing] = await tx
          .select({ id: users.id })
          .from(workspaceMembers)
          .innerJoin(users, eq(users.id, workspaceMembers.userId))
          .where(
            and(
              eq(workspaceMembers.workspaceId, workspace),
              eq(workspaceMembers.active, true),
              eq(users.email, parsed.data.email),
            ),
          )
          .limit(1);
        if (existing) throw new WorkspaceError("invalid");
        await tx
          .update(workspaceInvitations)
          .set({ status: "revoked" })
          .where(
            and(
              eq(workspaceInvitations.workspaceId, workspace),
              eq(workspaceInvitations.email, parsed.data.email),
              eq(workspaceInvitations.status, "pending"),
            ),
          );
        await tx.insert(workspaceInvitations).values({
          workspaceId: workspace,
          invitedBy: actor,
          email: parsed.data.email,
          role: parsed.data.role,
          tokenHash: tokenHash(token),
          expiresAt: new Date(Date.now() + 7 * 24 * 60 * 60 * 1000),
        });
      });
      return token;
    },
    async revokeInvitation(actor: string, workspace: string, invitation: string) {
      return db.transaction(async (tx) => {
        const context = await membership(tx, actor, workspace);
        requireAdmin(context.member.role);
        await tx
          .update(workspaceInvitations)
          .set({ status: "revoked" })
          .where(
            and(
              eq(workspaceInvitations.id, z.uuid().parse(invitation)),
              eq(workspaceInvitations.workspaceId, workspace),
              eq(workspaceInvitations.status, "pending"),
            ),
          );
      });
    },
    async acceptInvitation(actor: string, token: string) {
      if (!/^[A-Za-z0-9_-]{43}$/.test(token)) throw new WorkspaceError("invitationUnavailable");
      return db.transaction(async (tx) => {
        const [candidate] = await tx
          .select({ workspaceId: workspaceInvitations.workspaceId })
          .from(workspaceInvitations)
          .where(eq(workspaceInvitations.tokenHash, tokenHash(token)))
          .limit(1);
        if (!candidate) throw new WorkspaceError("invitationUnavailable");
        await tx
          .select()
          .from(workspaces)
          .where(eq(workspaces.id, candidate.workspaceId))
          .for("update");
        const [invitation] = await tx
          .select()
          .from(workspaceInvitations)
          .where(eq(workspaceInvitations.tokenHash, tokenHash(token)))
          .for("update")
          .limit(1);
        if (invitation?.status !== "pending" || invitation.expiresAt <= new Date())
          throw new WorkspaceError("invitationUnavailable");
        const [user] = await tx
          .select()
          .from(users)
          .where(eq(users.id, z.uuid().parse(actor)))
          .limit(1);
        if (!user || user.email.toLowerCase() !== invitation.email)
          throw new WorkspaceError("invitationUnavailable");
        // OIDC adoption admitted only a verified email. Existing ownership/role is
        // preserved rather than overwritten by an older invitation.
        const [existing] = await tx
          .select()
          .from(workspaceMembers)
          .where(
            and(
              eq(workspaceMembers.workspaceId, invitation.workspaceId),
              eq(workspaceMembers.userId, actor),
            ),
          )
          .limit(1);
        if (!existing?.active) {
          await tx
            .insert(workspaceMembers)
            .values({ workspaceId: invitation.workspaceId, userId: actor, role: invitation.role })
            .onConflictDoUpdate({
              target: [workspaceMembers.workspaceId, workspaceMembers.userId],
              set: { active: true, role: invitation.role },
            });
        }
        await tx
          .update(workspaceInvitations)
          .set({ status: "accepted" })
          .where(eq(workspaceInvitations.id, invitation.id));
        await enqueue(
          tx,
          invitation.workspaceId,
          { kind: "member.sync", userId: actor },
          actor,
          existing?.generation ?? 0,
        );
        return invitation.workspaceId;
      });
    },
    async removeMember(actor: string, workspace: string, target: string) {
      await db.transaction(async (tx) => {
        await tx
          .select()
          .from(workspaces)
          .where(eq(workspaces.id, z.uuid().parse(workspace)))
          .for("update");
        const context = await membership(tx, actor, workspace);
        requireAdmin(context.member.role);
        const [member] = await tx
          .select()
          .from(workspaceMembers)
          .where(
            and(
              eq(workspaceMembers.workspaceId, workspace),
              eq(workspaceMembers.userId, z.uuid().parse(target)),
            ),
          )
          .limit(1);
        if (!member || member.role === "owner") throw new WorkspaceError("ownerProtected");
        if (member.role === "admin" && context.member.role !== "owner")
          throw new WorkspaceError("forbidden");
        const [removed] = await tx
          .update(workspaceMembers)
          .set({
            active: false,
            generation: sql`${workspaceMembers.generation}+1`,
            engineGeneration: null,
          })
          .where(
            and(eq(workspaceMembers.workspaceId, workspace), eq(workspaceMembers.userId, target)),
          )
          .returning();
        await enqueue(
          tx,
          workspace,
          { kind: "member.remove", userId: target },
          actor,
          removed.generation,
        );
      });
    },
    async assignAccess(actor: string, workspace: string, input: unknown) {
      const intent = operationIntentSchema.parse(input);
      if (intent.kind !== "grant.replace") throw new WorkspaceError("invalid");
      await db.transaction(async (tx) => {
        await tx.select().from(workspaces).where(eq(workspaces.id, workspace)).for("update");
        const context = await membership(tx, actor, workspace);
        requireAdmin(context.member.role);
        if (context.workspace.subscription !== "active") throw new WorkspaceError("forbidden");
        const target = await membership(tx, intent.userId, workspace);
        await enqueue(tx, workspace, intent, actor, target.member.generation);
      });
    },
    async pendingOperations(actor: string, workspace: string) {
      const context = await membership(db, actor, workspace);
      requireAdmin(context.member.role);
      const [count] = await db
        .select({ count: sql<number>`count(*)::int` })
        .from(engineOperations)
        .where(
          and(
            eq(engineOperations.workspaceId, workspace),
            sql`${engineOperations.status} IN ('pending','failed')`,
          ),
        );
      return count?.count ?? 0;
    },
  };
}
