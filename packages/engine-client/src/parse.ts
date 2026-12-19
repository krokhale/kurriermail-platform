import { z } from "zod";
import { emailSchema } from "./mail";
import { type Call, type Failure, methodResult, read } from "./method";
import {
  bodyStructure,
  headerSchema,
  leafPartSchema,
  partBlobId,
  structureProperties,
} from "./mime";
import { type Actor, JMAP_MAIL, JMAP_PREVIEW, type JmapSession } from "./types";

const blob = z
  .string()
  .min(1)
  .max(255)
  .regex(/^[A-Za-z0-9_-]+$/);
const optionsSchema = z
  .object({
    fetchTextBodyValues: z.boolean().optional(),
    fetchHTMLBodyValues: z.boolean().optional(),
    fetchAllBodyValues: z.boolean().optional(),
    maxBodyValueBytes: z.number().int().min(0).max(Number.MAX_SAFE_INTEGER).optional(),
    includeHeaders: z.boolean().optional(),
  })
  .strict();
const parts = z.array(leafPartSchema).max(512);
const parsedEmail = emailSchema.extend({
  id: z.null(),
  threadId: z.null(),
  mailboxIds: z.null(),
  keywords: z.null(),
  receivedAt: z.null(),
  blobId: blob,
  bodyStructure,
  textBody: parts,
  htmlBody: parts,
  attachments: parts,
  headers: z.array(headerSchema).max(1024).optional(),
});
const boundedMap = z
  .unknown()
  .refine(
    (value) =>
      value !== null &&
      typeof value === "object" &&
      !Array.isArray(value) &&
      Object.keys(value).length > 0 &&
      Object.keys(value).length <= 100,
  );
const failures = z.array(blob).min(1).max(100).nullable();
const rawSource = /^(e|u)_([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})$/;
const localPath = /^1(?:\.[1-9][0-9]*){0,30}$/;
function descendantPrefix(source: string) {
  const raw = rawSource.exec(source);
  if (raw) return raw[1] === "e" ? `p_${raw[2]}_` : `d1_u_${raw[2]}_`;
  if (!partBlobId.safeParse(source).success) return undefined;
  return source.startsWith("p_") ? `d1_e_${source.slice(2)}_m_` : `${source}_m_`;
}
const responseSchema = z.object({
  accountId: z.uuid(),
  parsed: boundedMap.pipe(z.record(blob, parsedEmail)).nullable(),
  notParsable: failures,
  notFound: failures,
});
export type ParsedEmail = z.infer<typeof parsedEmail>;
export type ParsedMessages = z.infer<typeof responseSchema>;
export type ParseOptions = z.input<typeof optionsSchema>;

export function createParseClient(call: Call, failure: Failure) {
  return {
    // A parsed blob is not a mailbox Email: no invented ID, state or import.
    parseMessages: async (
      actor: Actor,
      session: JmapSession,
      accountId: string,
      blobIds: string[],
      options: ParseOptions = {},
    ): Promise<ParsedMessages> => {
      const account = z.uuid().parse(accountId);
      const inputs = z.array(blob).max(100).parse(blobIds);
      const { includeHeaders = false, ...fields } = optionsSchema.parse(options);
      if (
        !session.capabilities[JMAP_MAIL] &&
        !z
          .object({ features: z.object({ emailParse: z.literal(true) }) })
          .safeParse(session.capabilities[JMAP_PREVIEW]).success
      )
        throw failure("unsupportedCapability");
      const result = await call(actor, session, [
        [
          "Email/parse",
          {
            accountId: account,
            blobIds: inputs,
            ...fields,
            properties: Object.keys(parsedEmail.shape).filter(
              (name) => includeHeaders || name !== "headers",
            ),
            bodyProperties: [...structureProperties, ...(includeHeaders ? ["headers"] : [])],
          },
          "parse",
        ],
      ]);
      if (result.methodResponses.length !== 1 || result.methodResponses[0]?.[2] !== "parse")
        throw failure("invalidResponse");
      const response = read(
        responseSchema,
        methodResult(result, "Email/parse", "parse", failure),
        failure,
      );
      if (response.accountId !== account) throw failure("invalidResponse");
      const expected = new Set(inputs);
      const outcomes = [
        ...Object.keys(response.parsed ?? {}),
        ...(response.notParsable ?? []),
        ...(response.notFound ?? []),
      ];
      if (
        new Set(outcomes).size !== outcomes.length ||
        expected.size !== outcomes.length ||
        outcomes.some((id) => !expected.has(id))
      )
        throw failure("invalidResponse");
      const order = new Map([...expected].map((id, index) => [id, index]));
      for (const rejected of [response.notParsable, response.notFound]) {
        let previous = -1;
        for (const id of rejected ?? []) {
          const position = order.get(id);
          if (position === undefined || position <= previous) throw failure("invalidResponse");
          previous = position;
        }
      }
      for (const [id, message] of Object.entries(response.parsed ?? {})) {
        if (message.blobId !== id) throw failure("invalidResponse");
        const prefix = descendantPrefix(id);
        if (!prefix) throw failure("invalidResponse");
        if (!includeHeaders) delete message.headers;
        else if (message.headers === undefined) throw failure("invalidResponse");
        const pending = [
          message.bodyStructure,
          ...message.textBody,
          ...message.htmlBody,
          ...message.attachments,
        ];
        while (pending.length) {
          const part = pending.pop();
          if (
            !part ||
            (includeHeaders && part.headers === undefined) ||
            (part.blobId !== null &&
              (part.partId === null ||
                !localPath.test(part.partId) ||
                !part.blobId.startsWith(prefix) ||
                part.blobId.slice(prefix.length) !== part.partId.replaceAll(".", "_")))
          )
            throw failure("invalidResponse");
          if (!includeHeaders) delete part.headers;
          pending.push(...(part.subParts ?? []));
        }
      }
      return response;
    },
  };
}
