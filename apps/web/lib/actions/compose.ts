"use server";
import { EngineError, type Identity, type ReplyHeaders } from "@kurrier/engine";
import { WorkspaceError } from "@kurrier/workspaces";
import { decode, type FormState, handleAction } from "@kurrier/ui/forms";
import { z } from "zod";
import { mailContext } from "../helpers/mail/context";
import { observeCompose } from "../helpers/mail/compose-events";
import { draftIdentity } from "../helpers/mail/draft-identity";
import { dictionaryFor } from "../i18n/dictionaries";

type Result = FormState<{ id?: string; uncertain?: boolean }>;
function addresses(value: string) {
  if (!value.trim()) return [];
  return z
    .array(z.email().regex(/^[\x21-\x7e]+$/))
    .max(50)
    .parse(value.split(",").map((part) => part.trim()))
    .map((email) => ({ email }));
}
async function execute(
  work: () => Promise<{ id: string }>,
  operation: "mail.draft.save" | "mail.submission.enqueue",
): Promise<Result> {
  const { mail, common } = await dictionaryFor("en");
  let uncertain = false;
  const result = await handleAction(
    async () => ({ success: true, data: await observeCompose(operation, work) }),
    (error) => {
      uncertain =
        !(error instanceof z.ZodError) &&
        !(error instanceof WorkspaceError) &&
        !(error instanceof EngineError && error.status >= 400 && error.status < 500);
      if (uncertain) return mail.uncertain;
      if (
        error instanceof EngineError &&
        ["stateMismatch", "idempotencyConflict"].includes(error.code)
      )
        return mail.conflict;
      if (
        error instanceof EngineError &&
        ["invalidRecipients", "noRecipients"].includes(error.code)
      )
        return mail.invalidRecipients;
      return error instanceof z.ZodError ? common.invalid : common.forbidden;
    },
  );
  return { ...result, ...(uncertain ? { data: { uncertain: true } } : {}) };
}
export async function saveDraft(
  workspaceId: string,
  accountId: string,
  draftsId: string,
  mutationId: string,
  state: string,
  replaceId: string | null,
  identitySnapshot: Identity[],
  replyHeaders: ReplyHeaders,
  _previous: FormState,
  data: FormData,
): Promise<Result> {
  const result = await execute(async () => {
    const fields = z
      .object({
        identityId: z.uuid(),
        subject: z.string().max(500),
        to: z.string().max(8192),
        cc: z.string().max(8192),
        bcc: z.string().max(8192),
        body: z.string().max(32768),
      })
      .parse(decode(data));
    const { engine, actor, session } = await mailContext(workspaceId);
    const identity = draftIdentity(
      identitySnapshot,
      await engine.mail.identities(actor, session, accountId),
      fields.identityId,
    );
    return engine.mail.saveDraft(actor, session, accountId, {
      identityId: identity.id,
      from: { email: identity.email, name: identity.name },
      to: addresses(fields.to),
      cc: addresses(fields.cc),
      bcc: addresses(fields.bcc),
      subject: fields.subject,
      body: fields.body,
      mutationId,
      draftsId,
      inReplyTo: replyHeaders.inReplyTo,
      references: replyHeaders.references,
      ...(replaceId ? { replaceId, ifInState: state } : {}),
    });
  }, "mail.draft.save");
  // The client navigates to the new immutable draft ID. Revalidating this
  // route first would render the now-deleted old draft before consuming the result.
  return result;
}
export async function sendDraft(
  workspaceId: string,
  accountId: string,
  emailId: string,
  identityId: string,
  draftsId: string,
  sentId: string,
  mutationId: string,
  _previous: FormState,
  _data: FormData,
): Promise<Result> {
  const result = await execute(async () => {
    const { engine, actor, session } = await mailContext(workspaceId);
    const id = await engine.mail.submit(actor, session, accountId, {
      emailId,
      identityId,
      draftsId,
      sentId,
      mutationId,
    });
    return { id };
  }, "mail.submission.enqueue");
  // Navigate to the fresh submission ID; the current draft has left Drafts.
  // Mail views reconcile canonical state through their initial stream snapshot.
  return result;
}
