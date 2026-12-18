import { randomUUID } from "node:crypto";
import { JMAP_PREVIEW } from "@kurrier/engine";
import { notFound } from "next/navigation";
import { Suspense } from "react";
import { z } from "zod";
import { mailContext } from "@/lib/helpers/mail/context";
import { emailSchema, listMailboxes, method } from "@/lib/helpers/mail/data";
import { getDictionary } from "@/lib/i18n/dictionaries";
import { ComposeForm } from "./compose-form";
type Route = { workspaceId: string; accountId: string; draftId?: string };
async function Content({ route }: { route: Promise<Route> }) {
  const { workspaceId, accountId, draftId } = await route;
  const dictionary = await getDictionary();
  const { engine, actor, session } = await mailContext(workspaceId);
  if (!z.uuid().safeParse(accountId).success || !session.accounts[accountId]) notFound();
  const capability = z
    .object({ features: z.object({ drafts: z.boolean(), internalSubmission: z.boolean() }) })
    .safeParse(session.capabilities[JMAP_PREVIEW]);
  if (
    !capability.success ||
    !capability.data.features.drafts ||
    !capability.data.features.internalSubmission
  )
    return <p className="p-8">{dictionary.mail.sendingUnavailable}</p>;
  const identities = await engine.mail.identities(actor, session, accountId);
  if (!identities.length) return <p className="p-8">{dictionary.mail.noSendAs}</p>;
  const folders = await listMailboxes(engine, actor, session, accountId);
  const drafts = folders.find((folder) => folder.role === "drafts"),
    sent = folders.find((folder) => folder.role === "sent");
  if (!drafts || !sent) notFound();
  if (draftId && !z.uuid().safeParse(draftId).success) notFound();
  const result = z
    .object({ state: z.string(), list: z.array(emailSchema) })
    .parse(
      await method(engine, actor, session, "Email/get", {
        accountId,
        ids: draftId ? [draftId] : [],
        fetchTextBodyValues: true,
        maxBodyValueBytes: 65536,
      }),
    );
  const item = result.list[0] ?? null;
  if (draftId && (!item || !item.keywords.$draft)) notFound();
  const editable =
    !item ||
    (!item.hasAttachment &&
      !item.htmlBody?.length &&
      item.textBody?.length === 1 &&
      !item.bodyValues?.[item.textBody[0].partId]?.isTruncated &&
      identities.some(
        (identity) => identity.email.toLowerCase() === item.from?.[0]?.email.toLowerCase(),
      ));
  return (
    <section className="mx-auto w-full max-w-3xl p-5 sm:p-8">
      <h1 className="mb-5 text-2xl font-semibold">
        {item ? dictionary.mail.editDraft : dictionary.mail.compose}
      </h1>
      {editable ? (
        <ComposeForm
          key={draftId ?? "new"}
          workspaceId={workspaceId}
          accountId={accountId}
          draftsId={drafts.id}
          sentId={sent.id}
          state={result.state}
          mutationId={randomUUID()}
          sendMutationId={randomUUID()}
          item={item}
          identities={identities}
          labels={dictionary.mail}
          common={dictionary.common}
        />
      ) : (
        <p>{dictionary.mail.draftReadOnly}</p>
      )}
    </section>
  );
}
export function ComposePage({ route }: { route: Promise<Route> }) {
  return (
    <Suspense fallback={<div className="p-8" aria-busy="true" />}>
      <Content route={route} />
    </Suspense>
  );
}
