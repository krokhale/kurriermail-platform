import { z } from "zod";
import type { Actor, JmapResponse, JmapSession, Json, MethodCall } from "./types";

const id = z.uuid();
const address = z.object({
  email: z.email().regex(/^[\x21-\x7e]+$/),
  name: z.string().nullable().optional(),
});
const identity = z.object({ id, email: z.email(), name: z.string() });
export type Identity = z.infer<typeof identity>;
export const draftInput = z.object({
  identityId: id,
  from: address,
  to: z.array(address).max(50),
  cc: z.array(address).max(50).default([]),
  bcc: z.array(address).max(50).default([]),
  subject: z.string().max(500),
  body: z.string().refine((value) => Buffer.byteLength(value, "utf8") <= 32768),
  attachments: z
    .array(
      z.object({
        blobId: z.string().max(100),
        type: z.string().max(128),
        name: z.string().max(256),
      }),
    )
    .max(10)
    .optional(),
  mutationId: id,
  draftsId: id,
  replaceId: id.optional(),
  ifInState: z.string().max(2048).optional(),
});
export type DraftInput = z.input<typeof draftInput>;
export const submissionSchema = z.object({
  id,
  emailId: id,
  identityId: id,
  undoStatus: z.enum(["pending", "final"]),
  kurrierDelivery: z.object({
    transport: z.literal("internal"),
    status: z.enum(["queued", "delivered", "failed"]),
    errorCode: z.string().nullable(),
  }),
});
export type Submission = z.infer<typeof submissionSchema>;

export function createSubmissionClient(
  call: (actor: Actor, session: JmapSession, calls: MethodCall[]) => Promise<JmapResponse>,
  failure: (code: string, status?: number) => Error,
) {
  const safeCodes = new Set([
    "forbidden",
    "stateMismatch",
    "invalidRecipients",
    "noRecipients",
    "invalidEmail",
    "invalidProperties",
    "notFound",
    "tooLarge",
    "idempotencyConflict",
    "forbiddenFrom",
    "forbiddenMailFrom",
    "tooManyRecipients",
  ]);
  function read<T>(schema: z.ZodType<T>, value: unknown): T {
    const result = schema.safeParse(value);
    if (!result.success) throw failure("invalidResponse");
    return result.data;
  }
  async function method(
    actor: Actor,
    session: JmapSession,
    name: string,
    args: Record<string, Json>,
  ) {
    let result: JmapResponse;
    try {
      result = await call(actor, session, [[name, args, "compose"]]);
    } catch (error) {
      if (error instanceof z.ZodError) throw failure("invalidResponse");
      throw error;
    }
    const response = result.methodResponses.find((entry) => entry[2] === "compose");
    if (!response) throw failure("invalidResponse");
    if (response[0] === "error") {
      const code = response[1].type;
      if (code === "serverFail" || code === "serverUnavailable") throw failure("unavailable", 503);
      throw failure(typeof code === "string" && safeCodes.has(code) ? code : "rejected", 400);
    }
    if (response[0] !== name) throw failure("invalidResponse");
    return response[1];
  }
  function created(result: Record<string, Json>) {
    const parsed = read(
      z.object({
        created: z.record(z.string(), z.object({ id })).optional(),
        notCreated: z.record(z.string(), z.object({ type: z.string() })).optional(),
        newState: z.string().optional(),
      }),
      result,
    );
    const error = parsed.notCreated?.item;
    if (error) throw failure(safeCodes.has(error.type) ? error.type : "rejected", 400);
    if (!parsed.created?.item) throw failure("invalidResponse");
    return { id: parsed.created.item.id, state: parsed.newState };
  }
  return {
    identities: async (actor: Actor, session: JmapSession, accountId: string) =>
      read(
        z.object({ list: z.array(identity) }),
        await method(actor, session, "Identity/get", {
          accountId: id.parse(accountId),
          ids: null,
        }),
      ).list,
    saveDraft: async (actor: Actor, session: JmapSession, accountId: string, input: DraftInput) => {
      const value = draftInput.parse(input);
      // Identity is resolved again by the engine; a caller-provided address grants no Send-as rights.
      const result = await method(actor, session, "Email/set", {
        accountId: id.parse(accountId),
        kurrierClientMutationId: value.mutationId,
        ...(value.replaceId ? { kurrierReplaceDraftId: value.replaceId } : {}),
        ...(value.ifInState ? { ifInState: value.ifInState } : {}),
        create: {
          item: {
            from: [value.from],
            to: value.to,
            cc: value.cc,
            bcc: value.bcc,
            subject: value.subject,
            textBody: [{ partId: "text", type: "text/plain" }],
            bodyValues: { text: { value: value.body } },
            ...(value.attachments ? { attachments: value.attachments } : {}),
            mailboxIds: { [value.draftsId]: true },
            keywords: { $draft: true, $seen: true },
          },
        },
      });
      return created(result);
    },
    submit: async (
      actor: Actor,
      session: JmapSession,
      accountId: string,
      input: {
        emailId: string;
        identityId: string;
        mutationId: string;
        draftsId: string;
        sentId: string;
        ifInState?: string;
      },
    ) => {
      const values = z
        .object({
          emailId: id,
          identityId: id,
          mutationId: id,
          draftsId: id,
          sentId: id,
          ifInState: z.string().max(2048).optional(),
        })
        .parse(input);
      const result = await method(actor, session, "EmailSubmission/set", {
        accountId: id.parse(accountId),
        kurrierClientMutationId: values.mutationId,
        ...(values.ifInState ? { ifInState: values.ifInState } : {}),
        create: { item: { emailId: values.emailId, identityId: values.identityId } },
        onSuccessUpdateEmail: {
          "#item": {
            [`mailboxIds/${values.draftsId}`]: null,
            [`mailboxIds/${values.sentId}`]: true,
            "keywords/$draft": null,
          },
        },
      });
      return created(result).id;
    },
    submission: async (
      actor: Actor,
      session: JmapSession,
      accountId: string,
      submissionId: string,
    ) => {
      const result = read(
        z.object({ list: z.array(submissionSchema) }),
        await method(actor, session, "EmailSubmission/get", {
          accountId: id.parse(accountId),
          ids: [id.parse(submissionId)],
        }),
      );
      if (!result.list[0]) throw failure("notFound", 404);
      return result.list[0];
    },
  };
}
