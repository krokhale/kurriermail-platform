"use server";
import { decode, type FormState, handleAction } from "@kurrier/ui/forms";
import { revalidatePath } from "next/cache";
import { z } from "zod";
import { reconcileWorkspace } from "../helpers/engine/reconcile";
import { hostingContext } from "../helpers/hosting/context";
import { observeWorkspace } from "../helpers/operation-events";
import { workspaceServices } from "../helpers/workspaces";
import { dictionaryFor } from "../i18n/dictionaries";

const newAccount = z.object({ externalKey: z.uuid(), name: z.string().trim().min(1).max(100) });
const newAddress = z.object({ externalKey: z.uuid(), accountId: z.uuid(), email: z.email() });
export async function createMailAccount(
  workspaceId: string,
  _state: FormState,
  data: FormData,
): Promise<FormState> {
  const dictionary = await dictionaryFor("en");
  return handleAction(
    async () => {
      const context = await hostingContext(workspaceId);
      const fields = newAccount.parse(decode(data));
      await observeWorkspace("hosting.account.create", () =>
        context.engine.management.accounts.upsert(
          context.tenantId,
          fields.externalKey,
          { displayName: fields.name, active: true },
          `${fields.externalKey}:account`,
        ),
      );
      revalidatePath(`/en/w/${workspaceId}/dashboard/kurrier-mail`);
      return { success: true, message: dictionary.common.saved };
    },
    () => dictionary.common.unavailable,
  );
}
export async function createMailAddress(
  workspaceId: string,
  _state: FormState,
  data: FormData,
): Promise<FormState> {
  const dictionary = await dictionaryFor("en");
  return handleAction(
    async () => {
      const context = await hostingContext(workspaceId);
      const fields = newAddress.parse(decode(data));
      await observeWorkspace("hosting.address.create", () =>
        context.engine.management.addresses.upsert(
          context.tenantId,
          fields.externalKey,
          { accountId: fields.accountId, email: fields.email, active: true },
          `${fields.externalKey}:address`,
        ),
      );
      revalidatePath(`/en/w/${workspaceId}/dashboard/kurrier-mail`);
      return { success: true, message: dictionary.common.saved };
    },
    () => dictionary.common.unavailable,
  );
}
export async function assignAccountAccess(
  workspaceId: string,
  accountId: string,
  _state: FormState,
  data: FormData,
): Promise<FormState> {
  const dictionary = await dictionaryFor("en");
  return handleAction(
    async () => {
      const context = await hostingContext(workspaceId);
      const input = z
        .object({
          userId: z.uuid(),
          read: z.boolean(),
          modify: z.boolean(),
          sendAsAddressIds: z.array(z.uuid()),
        })
        .parse(decode(data, { booleans: ["read", "modify"], arrays: ["sendAsAddressIds"] }));
      const target = (await workspaceServices().members(context.user.id, workspaceId)).find(
        (member) => member.id === input.userId,
      );
      if (!target?.enginePrincipalId) throw Error("Membership setup is pending");
      await observeWorkspace("hosting.access.assign", () =>
        workspaceServices().assignAccess(context.user.id, workspaceId, {
          kind: "grant.replace",
          accountId: z.uuid().parse(accountId),
          userId: target.id,
          read: input.read,
          modify: input.modify,
          sendAsAddressIds: input.sendAsAddressIds,
        }),
      );
      await reconcileWorkspace(workspaceId);
      revalidatePath(`/en/w/${workspaceId}/dashboard/kurrier-mail`);
      revalidatePath(`/en/w/${workspaceId}/dashboard/mail`);
      return { success: true, message: dictionary.hosting.accessQueued };
    },
    () => dictionary.common.unavailable,
  );
}
