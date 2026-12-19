import { z } from "zod";
import { supportsReplyContext, usesReplyContext } from "./reply-context";
import {
  JMAP_CORE,
  JMAP_MAIL,
  JMAP_PREVIEW,
  JMAP_SUBMISSION,
  JMAP_VACATION,
  type JmapSession,
  type MethodCall,
} from "./types";

// RFC8621 advertises Mail, Submission and VacationResponse independently.
// A Mail capability alone cannot authorize a Submission or vendor method call.
const mail = new Set([
  "Mailbox/get",
  "Mailbox/changes",
  "Mailbox/query",
  "Mailbox/queryChanges",
  "Mailbox/set",
  "Thread/get",
  "Thread/changes",
  "Email/get",
  "Email/changes",
  "Email/query",
  "Email/queryChanges",
  "Email/set",
  "Email/copy",
  "Email/import",
  "Email/parse",
  "SearchSnippet/get",
]);
const submission = new Set([
  "Identity/get",
  "Identity/changes",
  "Identity/set",
  "EmailSubmission/get",
  "EmailSubmission/changes",
  "EmailSubmission/query",
  "EmailSubmission/queryChanges",
  "EmailSubmission/set",
]);
export function requestCapabilities(
  session: JmapSession,
  calls: MethodCall[],
  unsupported: () => Error,
): string[] {
  const present = (name: string) => {
    const value = session.capabilities[name];
    return value !== null && typeof value === "object" && !Array.isArray(value);
  };
  if (!present(JMAP_CORE)) throw unsupported();
  const using = new Set([JMAP_CORE]);
  const preview = z
    .object({ supportedMethods: z.array(z.string()) })
    .safeParse(session.capabilities[JMAP_PREVIEW]);
  for (const [name, arguments_] of calls) {
    if (name === "Core/echo") continue;
    const copyReplay =
      name === "Email/copy" && Object.hasOwn(arguments_, "kurrierClientMutationId");
    const parentContext = usesReplyContext(name, arguments_);
    if (parentContext && !supportsReplyContext(session)) throw unsupported();
    if (
      copyReplay &&
      !z
        .object({ features: z.object({ crossAccountCopy: z.literal(true) }) })
        .safeParse(session.capabilities[JMAP_PREVIEW]).success
    )
      throw unsupported();
    const standard = mail.has(name)
      ? JMAP_MAIL
      : submission.has(name)
        ? JMAP_SUBMISSION
        : ["VacationResponse/get", "VacationResponse/set"].includes(name)
          ? JMAP_VACATION
          : undefined;
    if (standard && present(standard)) using.add(standard);
    else if (preview.success && preview.data.supportedMethods.includes(name))
      using.add(JMAP_PREVIEW);
    else throw unsupported();
    if (copyReplay || parentContext) using.add(JMAP_PREVIEW);
  }
  return [...using];
}
