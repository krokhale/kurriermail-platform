import { z } from "zod";
import { deliverySchema } from "./delivery";
import {
  type Call,
  createMethodCaller,
  type Failure,
  methodError,
  read as readValue,
} from "./method";
import { replyContext, supportsReplyContext } from "./reply-context";
import type { Actor, JmapSession, Json } from "./types";

const id = z.uuid();
const address = z.object({
  email: z.email().regex(/^[\x21-\x7e]+$/),
  name: z.string().nullable().optional(),
});
const identity = z.object({ id, email: z.email(), name: z.string() });
export type Identity = z.infer<typeof identity>;
const readId = id.refine((value) => value === value.toLowerCase());
const identityDetails = identity.extend({
  id: readId,
  replyTo: z.array(address).nullable(),
  bcc: z.array(address).nullable(),
  textSignature: z.string(),
  htmlSignature: z.string(),
  mayDelete: z.boolean(),
});
export type IdentityDetails = z.infer<typeof identityDetails>;
export const replyHeaders = z
  .object({
    inReplyTo: z
      .array(
        z
          .string()
          .min(3)
          .max(998)
          .regex(/^[\x21-\x7e]+$/)
          .regex(/^[^<>]+@[^<>]+$/),
      )
      .max(100)
      .optional(),
    references: z
      .array(
        z
          .string()
          .min(3)
          .max(998)
          .regex(/^[\x21-\x7e]+$/)
          .regex(/^[^<>]+@[^<>]+$/),
      )
      .max(100)
      .optional(),
  })
  .strict();
export type ReplyHeaders = z.infer<typeof replyHeaders>;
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
  ...replyHeaders.shape,
  replyContext: replyContext.nullable().optional(),
});
export type DraftInput = z.input<typeof draftInput>;
export const submissionSchema = z.object({
  id,
  emailId: id,
  identityId: id,
  undoStatus: z.enum(["pending", "final"]),
  kurrierDelivery: deliverySchema,
});
export type Submission = z.infer<typeof submissionSchema>;
const identityResult = z.object({
  accountId: readId,
  state: z.string().min(1).max(2048),
  list: z.array(identityDetails).max(100),
  notFound: z.array(readId).max(100),
});
const submissionResult = z.object({
  accountId: readId,
  state: z.string().min(1).max(2048),
  list: z.array(submissionSchema.extend({ id: readId })).max(100),
  notFound: z.array(readId).max(100),
});
export type IdentityGetResult = z.infer<typeof identityResult>;
export type SubmissionGetResult = z.infer<typeof submissionResult>;

export function createSubmissionClient(call: Call, failure: Failure) {
  const read = <T>(schema: z.ZodType<T>, value: unknown) => readValue(schema, value, failure);
  const method = createMethodCaller(call, failure);
  async function getObjects<
    T extends { accountId: string; list: { id: string }[]; notFound: string[] },
  >(
    name: "Identity/get" | "EmailSubmission/get",
    schema: z.ZodType<T>,
    properties: string[],
    actor: Actor,
    session: JmapSession,
    accountId: string,
    ids: string[] | null,
  ): Promise<T> {
    const account = readId.parse(accountId);
    const requested = z.array(readId).max(100).nullable().parse(ids);
    const selected = requested === null ? null : [...new Set(requested)];
    const result = read(
      schema,
      await method(actor, session, name, {
        accountId: account,
        ids: selected,
        properties,
      }),
    );
    const outcomes = [...result.list.map((item) => item.id), ...result.notFound];
    if (
      result.accountId !== account ||
      new Set(outcomes).size !== outcomes.length ||
      (selected === null
        ? result.notFound.length !== 0
        : outcomes.length !== selected.length || outcomes.some((key) => !selected.includes(key)))
    )
      throw failure("invalidResponse");
    return result;
  }
  const getIdentities = (
    actor: Actor,
    session: JmapSession,
    accountId: string,
    ids: string[] | null = null,
  ) =>
    getObjects(
      "Identity/get",
      identityResult,
      Object.keys(identityDetails.shape),
      actor,
      session,
      accountId,
      ids,
    );
  const getSubmissions = (
    actor: Actor,
    session: JmapSession,
    accountId: string,
    ids: string[] | null = null,
  ) =>
    getObjects(
      "EmailSubmission/get",
      submissionResult,
      Object.keys(submissionSchema.shape),
      actor,
      session,
      accountId,
      ids,
    );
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
    if (error) throw methodError(failure, error.type);
    if (!parsed.created?.item) throw failure("invalidResponse");
    return { id: parsed.created.item.id, state: parsed.newState };
  }
  return {
    getIdentities,
    getSubmissions,
    identities: async (actor: Actor, session: JmapSession, accountId: string) =>
      (await getIdentities(actor, session, accountId)).list.map((item) => identity.parse(item)),
    saveDraft: async (actor: Actor, session: JmapSession, accountId: string, input: DraftInput) => {
      const value = draftInput.parse(input);
      if (value.replyContext !== undefined && !supportsReplyContext(session))
        throw failure("unsupportedCapability");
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
            ...(value.inReplyTo === undefined ? {} : { inReplyTo: value.inReplyTo }),
            ...(value.references === undefined ? {} : { references: value.references }),
            ...(value.replyContext === undefined
              ? {}
              : { kurrierReplyContext: value.replyContext }),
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
      const result = await getSubmissions(actor, session, accountId, [submissionId]);
      const item = result.list.find((value) => value.id === submissionId);
      if (!item) throw failure("notFound", 404);
      return item;
    },
  };
}
