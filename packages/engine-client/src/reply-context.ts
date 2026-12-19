import { z } from "zod";
import { type Call, createMethodCaller, type Failure, read } from "./method";
import { type Actor, JMAP_PREVIEW, type JmapSession, type Json } from "./types";

const id = z.uuid().refine((value) => value === value.toLowerCase());
export const replyContext = z.object({ parentEmailId: id }).strict();
export type ReplyContext = z.infer<typeof replyContext>;

export function supportsReplyContext(session: JmapSession) {
  return z
    .object({ features: z.object({ replyParentContext: z.literal(true) }) })
    .safeParse(session.capabilities?.[JMAP_PREVIEW]).success;
}

// Literal vendor properties need the extension even when standard Mail exists.
// Result-reference arguments remain raw protocol inputs, resolved by the engine.
export function usesReplyContext(name: string, args: Record<string, Json>) {
  if (name === "Email/get")
    return Array.isArray(args.properties) && args.properties.includes("kurrierReplyContext");
  if (
    name !== "Email/set" ||
    !args.create ||
    typeof args.create !== "object" ||
    Array.isArray(args.create)
  )
    return false;
  return Object.values(args.create).some(
    (item) =>
      item !== null &&
      typeof item === "object" &&
      !Array.isArray(item) &&
      Object.hasOwn(item, "kurrierReplyContext"),
  );
}

const result = z
  .object({
    accountId: id,
    state: z.string().min(1).max(2048),
    list: z.array(z.object({ id, kurrierReplyContext: replyContext.nullable() })).max(1),
    notFound: z.array(id).max(1),
  })
  .transform(({ list, ...rest }) => ({
    ...rest,
    list: list.map(({ id, kurrierReplyContext }) => ({ id, replyContext: kurrierReplyContext })),
  }));
export type DraftReplyContextResult = z.output<typeof result>;

export function createReplyContextClient(call: Call, failure: Failure) {
  const method = createMethodCaller(call, failure);
  return {
    getDraftReplyContext: async (
      actor: Actor,
      session: JmapSession,
      accountId: string,
      emailId: string,
    ) => {
      const account = id.parse(accountId),
        email = id.parse(emailId);
      if (!supportsReplyContext(session)) throw failure("unsupportedCapability");
      const value = read(
        result,
        await method(actor, session, "Email/get", {
          accountId: account,
          ids: [email],
          properties: ["id", "kurrierReplyContext"],
        }),
        failure,
      );
      const ids = [...value.list.map((item) => item.id), ...value.notFound];
      if (value.accountId !== account || ids.length !== 1 || ids[0] !== email)
        throw failure("invalidResponse");
      return value;
    },
  };
}
