"use server";
import { decode, type FormState, handleAction } from "@kurrier/ui/forms";
import { WorkspaceError } from "@kurrier/workspaces";
import { revalidatePath } from "next/cache";
import { redirect } from "next/navigation";
import { currentUser } from "../helpers/auth/session";
import { settings } from "../helpers/config";
import { reconcileWorkspace } from "../helpers/engine/reconcile";
import { observeWorkspace } from "../helpers/operation-events";
import { workspaceServices } from "../helpers/workspaces";
import { dictionaryFor } from "../i18n/dictionaries";

async function actor() {
  const user = await currentUser();
  if (!user) throw new WorkspaceError("forbidden");
  return user;
}
export async function createWorkspace(_previous: FormState, data: FormData): Promise<FormState> {
  const dictionary = await dictionaryFor("en");
  const result = await handleAction(
    async () => {
      const user = await actor();
      const fields = decode(data);
      const workspace = await observeWorkspace("workspace.create", () =>
        workspaceServices().create(user.id, fields.name),
      );
      return { success: true, data: { id: workspace.id } };
    },
    () => dictionary.common.invalid,
  );
  if (result.success && result.data) {
    revalidatePath("/en/workspaces");
    redirect(`/en/w/${result.data.id}/dashboard`);
  }
  return result;
}
export async function inviteMember(
  workspace: string,
  _previous: FormState,
  data: FormData,
): Promise<FormState> {
  const dictionary = await dictionaryFor("en");
  return handleAction(
    async () => {
      const user = await actor();
      const fields = decode(data);
      const token = await observeWorkspace("workspace.invite", () =>
        workspaceServices().invite(user.id, workspace, { email: fields.email, role: fields.role }),
      );
      revalidatePath(`/en/w/${workspace}/dashboard/members`);
      return {
        success: true,
        message: dictionary.members.inviteReady,
        data: { invitationUrl: `${settings().KURRIER_WEB_ORIGIN}/en/invitations/${token}` },
      };
    },
    () => dictionary.common.invalid,
  );
}
export async function removeMember(workspace: string, member: string): Promise<void> {
  const user = await actor();
  await observeWorkspace("workspace.member.remove", () =>
    workspaceServices().removeMember(user.id, workspace, member),
  );
  await reconcileWorkspace(workspace);
  revalidatePath(`/en/w/${workspace}/dashboard/members`);
}
export async function revokeInvitation(workspace: string, invitation: string): Promise<void> {
  const user = await actor();
  await observeWorkspace("workspace.invitation.revoke", () =>
    workspaceServices().revokeInvitation(user.id, workspace, invitation),
  );
  revalidatePath(`/en/w/${workspace}/dashboard/members`);
}
export async function acceptInvitation(token: string): Promise<void> {
  const user = await actor();
  const workspace = await observeWorkspace("workspace.invitation.accept", () =>
    workspaceServices().acceptInvitation(user.id, token),
  );
  await reconcileWorkspace(workspace);
  revalidatePath("/en/workspaces");
  redirect(`/en/w/${workspace}/dashboard`);
}
