import { z } from "zod";
import { messageKeywords, messageMailboxes } from "./messages";
import {
  type Call,
  canonicalUuid,
  completeItemPartition,
  createMethodCaller,
  type Failure,
  opaqueState,
  protocolId,
  read,
} from "./method";
import type { Actor, JmapSession } from "./types";

const receivedAt = z.iso.datetime({ offset: true }).refine((value) => {
  const fraction = /\.(\d+)(?=Z$|[+-]\d{2}:?\d{2}$)/.exec(value);
  // Inspect all original digits; parsed Date/chrono values can discard precision.
  if (fraction && /[1-9]/.test(fraction[1].slice(6))) return false;
  // Whole seconds suffice for UTC calendar-year validation. Never rewrite wire data.
  const whole = fraction
    ? value.slice(0, fraction.index) + value.slice(fraction.index + fraction[0].length)
    : value;
  const year = new Date(whole).getUTCFullYear();
  return year >= 0 && year <= 9999;
});
const item = z
  .object({
    blobId: protocolId,
    mailboxIds: messageMailboxes.refine((value) =>
      Object.keys(value).every((key) => canonicalUuid.safeParse(key).success),
    ),
    keywords: messageKeywords.optional(),
    receivedAt: receivedAt.optional(),
  })
  .strict();
const items = z.record(protocolId, item);
// Bound the record before the nested schema clones its item values.
const input = z
  .custom<z.input<typeof items>>(
    (value) =>
      value !== null &&
      typeof value === "object" &&
      !Array.isArray(value) &&
      Object.keys(value).length <= 100,
  )
  .pipe(items);
const imported = z.object({
  id: canonicalUuid,
  blobId: protocolId,
  threadId: canonicalUuid,
  size: z.number().int().nonnegative(),
});
const itemError = z.object({
  type: z.enum(["invalidProperties", "invalidEmail", "tooLarge", "forbidden", "notFound"]),
  properties: z
    .array(z.enum(["blobId", "mailboxIds", "keywords", "receivedAt"]))
    .max(4)
    .refine((value) => new Set(value).size === value.length)
    .optional(),
});
const result = z.object({
  accountId: canonicalUuid,
  oldState: opaqueState.nullable(),
  newState: opaqueState,
  created: z.record(protocolId, imported).nullable(),
  notCreated: z.record(protocolId, itemError).nullable(),
});
export type EmailImport = z.input<typeof item>;
export type ImportMessagesInput = z.input<typeof items>;
export type ImportMessagesResult = z.infer<typeof result>;

export function createImportClient(call: Call, failure: Failure) {
  const method = createMethodCaller(call, failure);
  return {
    importMessages: async (
      actor: Actor,
      session: JmapSession,
      accountId: string,
      emails: ImportMessagesInput,
      ifInState?: string,
    ): Promise<ImportMessagesResult> => {
      const target = canonicalUuid.parse(accountId),
        selected = input.parse(emails);
      const guard = opaqueState.optional().parse(ifInState);
      const response = read(
        result,
        await method(actor, session, "Email/import", {
          accountId: target,
          emails: selected,
          ...(guard === undefined ? {} : { ifInState: guard }),
        }),
        failure,
      );
      const created = Object.values(response.created ?? {});
      if (
        response.accountId !== target ||
        !completeItemPartition(
          Object.keys(selected),
          Object.keys(response.created ?? {}),
          Object.keys(response.notCreated ?? {}),
        ) ||
        new Set(created.map((email) => email.id)).size !== created.length ||
        (response.oldState !== null &&
          (created.length > 0
            ? response.newState === response.oldState
            : response.newState !== response.oldState))
      )
        throw failure("invalidResponse");
      return response;
    },
  };
}
