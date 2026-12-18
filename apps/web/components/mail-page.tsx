import { type Actor, JMAP_PREVIEW, type JmapSession } from "@kurrier/engine";
import { notFound, redirect } from "next/navigation";
import { Suspense } from "react";
import { z } from "zod";
import { currentUser } from "@/lib/helpers/auth/session";
import { engineClient } from "@/lib/helpers/engine/client";
import {
  type Email,
  type EmailSummary,
  listEmails,
  listMailboxes,
  type Mailbox,
  readSelectedEmail,
} from "@/lib/helpers/mail/data";
import { workspaceServices } from "@/lib/helpers/workspaces";
import { getDictionary } from "@/lib/i18n/dictionaries";
import { MailView } from "./mail-view";
export type MailRoute = {
  workspaceId: string;
  accountId?: string;
  mailboxId?: string;
  emailId?: string;
};
async function MailContent({ route: pendingRoute }: { route: MailRoute | Promise<MailRoute> }) {
  const route = await pendingRoute;
  const user = await currentUser();
  if (!user) redirect("/en/auth/sign-in");
  const context = await workspaceServices().membership(user.id, route.workspaceId);
  const dictionary = await getDictionary();
  if (context.workspace.subscription !== "active")
    return (
      <section className="p-8">
        <h1 className="text-2xl font-semibold">{dictionary.mail.title}</h1>
        <p className="mt-4">{dictionary.workspace.subscriptionRequired}</p>
      </section>
    );
  if (
    !context.workspace.engineTenantId ||
    context.member.engineGeneration !== context.member.generation
  )
    return <section className="p-8">{dictionary.workspace.syncPending}</section>;
  const actor: Actor = {
    authIssuer: user.authIssuer,
    authSubject: user.authSubject,
    tenantId: context.workspace.engineTenantId,
  };
  const engine = await engineClient();
  let session: JmapSession;
  try {
    session = await engine.mail.session(actor);
  } catch {
    return (
      <section className="p-8">
        <h1 className="text-2xl font-semibold">{dictionary.mail.title}</h1>
        <p className="mt-4">{dictionary.mail.unavailable}</p>
      </section>
    );
  }
  const accounts = Object.entries(session.accounts).map(([id, account]) => ({
    id,
    name: account.name,
  }));
  if (!accounts.length)
    return (
      <section className="p-8">
        <h1 className="text-2xl font-semibold">{dictionary.mail.title}</h1>
        <p className="mt-4">{dictionary.mail.empty}</p>
      </section>
    );
  const accountId = route.accountId ?? accounts[0].id;
  if (!session.accounts[accountId] || !z.uuid().safeParse(accountId).success) notFound();
  let folders: Mailbox[];
  try {
    folders = await listMailboxes(engine, actor, session, accountId);
  } catch {
    return (
      <section className="p-8">
        <h1 className="text-2xl font-semibold">{dictionary.mail.title}</h1>
        <p className="mt-4">{dictionary.mail.preview}</p>
      </section>
    );
  }
  const mailboxId =
    route.mailboxId ?? folders.find((folder) => folder.role === "inbox")?.id ?? folders[0]?.id;
  if (!mailboxId || !folders.some((folder) => folder.id === mailboxId)) notFound();
  let emails: EmailSummary[];
  let selected: EmailSummary | null;
  let content: Email | null = null;
  let bodyUnavailable = false;
  let conversation: EmailSummary[] = [];
  let conversationTotal = 0;
  const threadCounts: Record<string, number> = {};
  let threadFlags: Record<string, { unread: boolean; starred: boolean }> = {};
  const preview = z
    .object({
      features: z.object({
        drafts: z.boolean(),
        internalSubmission: z.boolean(),
        externalSubmission: z.boolean().optional(),
        threadGrouping: z.boolean().optional(),
        prepareReply: z.boolean().optional(),
        advancedQuery: z.boolean().optional(),
        resultReferences: z.boolean().optional(),
        attachmentDownload: z.boolean().optional(),
      }),
    })
    .safeParse(session.capabilities[JMAP_PREVIEW]);
  const threaded =
    preview.success &&
    preview.data.features.threadGrouping === true &&
    preview.data.features.advancedQuery === true &&
    preview.data.features.resultReferences === true;
  try {
    if (threaded) {
      const page = await engine.mail.getMailboxPage(actor, session, accountId, mailboxId);
      emails = page.list;
      threadFlags = page.flags;
    } else emails = await listEmails(engine, actor, session, accountId, mailboxId);
    const emailId = route.emailId ?? emails[0]?.id;
    if (emailId) {
      const read = await readSelectedEmail(engine, actor, session, accountId, emailId);
      selected = read.selected;
      content = read.content;
      bodyUnavailable = read.bodyUnavailable;
    } else selected = null;
    if (threaded) {
      const ids = [
        ...new Set([
          ...emails.map((email) => email.threadId),
          ...(selected ? [selected.threadId] : []),
        ]),
      ];
      const threads = await engine.mail.getThreads(actor, session, accountId, ids);
      for (const thread of threads.list) threadCounts[thread.id] = thread.emailIds.length;
      const selectedThread = threads.list.find((thread) => thread.id === selected?.threadId);
      if (selectedThread && selected) {
        conversationTotal = selectedThread.emailIds.length;
        const latest = selectedThread.emailIds.slice(-100);
        if (!latest.includes(selected.id)) {
          latest.shift();
          latest.unshift(selected.id);
        }
        const result = await engine.mail.getMessageSummaries(actor, session, accountId, latest);
        const byId = new Map(result.list.map((email) => [email.id, email]));
        conversation = latest.flatMap((id) => {
          const email = byId.get(id);
          return email ? [email] : [];
        });
      }
    }
  } catch {
    return (
      <section className="p-8">
        <h1 className="text-2xl font-semibold">{dictionary.mail.title}</h1>
        <p className="mt-4">{dictionary.mail.unavailable}</p>
      </section>
    );
  }
  if (route.emailId && !selected) notFound();
  let canCompose = false;
  if (
    preview.success &&
    preview.data.features.drafts &&
    (preview.data.features.internalSubmission || preview.data.features.externalSubmission)
  ) {
    try {
      canCompose = (await engine.mail.identities(actor, session, accountId)).length > 0;
    } catch {
      /* Mail reading remains available during an identity lookup outage. */
    }
  }
  return (
    <MailView
      {...route}
      accountId={accountId}
      accounts={accounts}
      mailboxId={mailboxId}
      folders={folders}
      emails={emails}
      selected={selected}
      content={content}
      bodyUnavailable={bodyUnavailable}
      conversation={conversation}
      conversationTotal={conversationTotal}
      threadCounts={threadCounts}
      threadFlags={threadFlags}
      canModify={!session.accounts[accountId].isReadOnly}
      canCompose={canCompose}
      canReply={canCompose && preview.success && preview.data.features.prepareReply === true}
      canDownload={preview.success && preview.data.features.attachmentDownload === true}
      dictionary={{ mail: dictionary.mail, common: dictionary.common }}
    />
  );
}
export function MailPage({ route }: { route: MailRoute | Promise<MailRoute> }) {
  return (
    <Suspense fallback={<div className="p-6" aria-busy="true" />}>
      <MailContent route={route} />
    </Suspense>
  );
}
