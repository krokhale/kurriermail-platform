import { FileText, Folder, Inbox, Mail, PenLine, Send, Star, Trash2 } from "lucide-react";
import Link from "next/link";
import type { Email, EmailSummary, Mailbox } from "@/lib/helpers/mail/data";
import type { Dictionary } from "@/lib/i18n/dictionaries";
import { MailActions } from "./mail-actions";
import { MailLiveUpdates } from "./mail-live-updates";
import { MailRefresh } from "./mail-refresh";

const folderIcons = { inbox: Inbox, sent: Send, drafts: FileText, trash: Trash2 };
export function MailView({
  workspaceId,
  accountId,
  accounts,
  mailboxId,
  emailId,
  folders,
  emails,
  selected,
  content,
  bodyUnavailable,
  conversation,
  conversationTotal,
  threadCounts,
  threadFlags,
  canModify,
  canCompose,
  canReply,
  canDownload,
  dictionary,
}: {
  workspaceId: string;
  accountId: string;
  accounts: { id: string; name: string }[];
  mailboxId: string;
  emailId?: string;
  folders: Mailbox[];
  emails: EmailSummary[];
  selected: EmailSummary | null;
  content: Email | null;
  bodyUnavailable: boolean;
  conversation: EmailSummary[];
  conversationTotal: number;
  threadCounts: Record<string, number>;
  threadFlags: Record<string, { unread: boolean; starred: boolean }>;
  canModify: boolean;
  canCompose: boolean;
  canReply: boolean;
  canDownload: boolean;
  dictionary: Pick<Dictionary, "mail" | "common">;
}) {
  const base = `/en/w/${workspaceId}/dashboard/mail`;
  const text = dictionary.mail;
  const body = content?.textBody
    ?.map((part) => content.bodyValues?.[part.partId]?.value ?? "")
    .join("\n\n");
  return (
    <div className="flex h-[calc(100svh-3.5rem)] max-h-[calc(100svh-3.5rem)] min-h-0 flex-1 flex-col">
      <MailLiveUpdates workspaceId={workspaceId} />
      <header className="flex flex-wrap items-center justify-between gap-3 border-b px-5 py-4">
        <div className="flex items-center gap-3">
          <h1 className="text-lg font-semibold">{text.title}</h1>
          <nav className="flex flex-wrap gap-2 text-xs" aria-label={text.title}>
            {accounts.map((account) => (
              <Link
                className={`rounded-md px-2 py-1 ${account.id === accountId ? "bg-accent font-medium" : "text-muted-foreground"}`}
                key={account.id}
                href={`${base}/${account.id}`}
              >
                {account.name}
              </Link>
            ))}
          </nav>
        </div>
        <div className="flex items-center gap-3">
          <MailRefresh label={text.refresh} />
          {canCompose ? (
            <Link
              className="flex items-center gap-2 rounded-lg bg-primary px-3 py-2 text-sm text-primary-foreground"
              href={`${base}/${accountId}/compose`}
            >
              <PenLine className="size-4" aria-hidden />
              {text.compose}
            </Link>
          ) : (
            <button
              type="button"
              disabled
              title={text.noSendAs}
              className="flex items-center gap-2 rounded-lg border px-3 py-2 text-sm opacity-50"
            >
              <PenLine className="size-4" aria-hidden />
              {text.compose}
            </button>
          )}
        </div>
      </header>
      <div className="flex min-h-0 flex-1 flex-col lg:grid lg:grid-cols-[9rem_minmax(15rem,22rem)_1fr]">
        <nav
          className={`${emailId ? "hidden" : "flex"} shrink-0 gap-1 overflow-x-auto border-b p-3 lg:block lg:overflow-y-auto lg:border-r lg:border-b-0`}
          aria-label={text.folders}
        >
          {folders.map((folder) => {
            const Icon = folderIcons[folder.role as keyof typeof folderIcons] ?? Folder;
            return (
              <Link
                key={folder.id}
                className={`mb-1 flex shrink-0 items-center gap-2 whitespace-nowrap rounded-lg px-3 py-2 text-sm ${folder.id === mailboxId ? "bg-accent font-medium" : "text-muted-foreground hover:bg-accent"}`}
                href={`${base}/${accountId}/${folder.id}`}
              >
                <Icon className="size-4 shrink-0" aria-hidden />
                <span className="truncate">
                  {folder.role && ["inbox", "drafts", "sent", "trash", "junk"].includes(folder.role)
                    ? text[folder.role as "inbox" | "drafts" | "sent" | "trash" | "junk"]
                    : folder.name}
                </span>
                {folder.unreadEmails > 0 && (
                  <span className="ml-auto text-xs tabular-nums">{folder.unreadEmails}</span>
                )}
              </Link>
            );
          })}
        </nav>
        <section
          className={`${emailId ? "hidden" : "block"} min-h-0 min-w-0 flex-1 overflow-y-auto border-b lg:block lg:border-r lg:border-b-0`}
          aria-label={text.title}
        >
          {emails.length ? (
            emails.map((email) => {
              const unread = threadFlags[email.threadId]?.unread ?? !email.keywords.$seen;
              const starred =
                threadFlags[email.threadId]?.starred ?? Boolean(email.keywords.$flagged);
              return (
                <Link
                  key={email.id}
                  href={`${base}/${accountId}/${mailboxId}/${email.id}`}
                  className={`block border-b px-4 py-4 ${selected?.threadId === email.threadId ? "border-l-2 border-l-primary bg-primary/5" : "hover:bg-accent/60"}`}
                >
                  <div className="flex items-center gap-2 text-sm">
                    <span className="sr-only">
                      {unread ? text.unreadConversation : text.readConversation}
                    </span>
                    <span
                      className={`min-w-0 flex-1 truncate ${unread ? "font-semibold" : "text-muted-foreground"}`}
                    >
                      {email.from?.[0]?.name || email.from?.[0]?.email || "—"}
                    </span>
                    {(threadCounts[email.threadId] ?? 0) > 1 && (
                      <span className="rounded-full bg-accent px-2 text-xs tabular-nums">
                        {threadCounts[email.threadId]}
                        <span className="sr-only"> {text.messages}</span>
                      </span>
                    )}
                    <time className="shrink-0 text-xs text-muted-foreground">
                      {new Intl.DateTimeFormat("en", {
                        month: "short",
                        day: "numeric",
                        timeZone: "UTC",
                      }).format(new Date(email.receivedAt))}
                    </time>
                    {starred && (
                      <>
                        <span className="sr-only">{text.starredConversation}</span>
                        <Star className="size-3 fill-primary text-primary" aria-hidden />
                      </>
                    )}
                  </div>
                  <div className={`mt-1 truncate text-sm ${unread ? "font-semibold" : ""}`}>
                    {email.subject || text.noSubject}
                  </div>
                  <p className="mt-1 line-clamp-2 text-xs leading-relaxed text-muted-foreground">
                    {email.preview}
                  </p>
                </Link>
              );
            })
          ) : (
            <p className="p-6 text-sm text-muted-foreground">{text.noMessages}</p>
          )}
        </section>
        <section
          className={`${emailId ? "block" : "hidden"} min-h-0 min-w-0 flex-1 overflow-y-auto p-6 lg:block`}
          aria-label={selected?.subject || text.selectMessage}
        >
          {selected ? (
            <article>
              <Link
                className="mb-5 inline-block text-sm text-primary underline lg:hidden"
                href={`${base}/${accountId}/${mailboxId}`}
              >
                {dictionary.common.back}
              </Link>
              {conversationTotal > 1 && (
                <nav className="mb-6 border-b pb-4" aria-label={text.conversation}>
                  <h2 className="mb-3 text-xs font-medium text-muted-foreground">
                    {conversationTotal} {text.messages}
                  </h2>
                  <ol className="grid gap-1">
                    {conversation.map((message) => (
                      <li key={message.id}>
                        <Link
                          href={`${base}/${accountId}/${mailboxId}/${message.id}`}
                          aria-current={message.id === selected.id ? "true" : undefined}
                          className={`flex min-w-0 items-center justify-between gap-3 rounded-md px-3 py-2 text-xs ${message.id === selected.id ? "bg-accent font-medium" : "text-muted-foreground hover:bg-accent/60"}`}
                        >
                          <span className="min-w-0 truncate">
                            {message.from?.[0]?.name || message.from?.[0]?.email || text.noSubject}
                            {message.keywords.$draft ? ` · ${text.drafts}` : ""}
                          </span>
                          <time className="shrink-0" dateTime={message.receivedAt}>
                            {new Intl.DateTimeFormat("en", {
                              month: "short",
                              day: "numeric",
                              hour: "numeric",
                              minute: "2-digit",
                              timeZone: "UTC",
                            }).format(new Date(message.receivedAt))}
                          </time>
                        </Link>
                      </li>
                    ))}
                  </ol>
                  {conversationTotal > conversation.length && (
                    <p className="mt-3 text-xs text-muted-foreground">{text.conversationLimit}</p>
                  )}
                </nav>
              )}
              <div className="flex items-start justify-between gap-4">
                <h2 className="text-xl font-semibold">{selected.subject || text.noSubject}</h2>
                {canModify && (
                  <MailActions
                    workspaceId={workspaceId}
                    accountId={accountId}
                    mailboxId={mailboxId}
                    emailId={selected.id}
                    seen={Boolean(selected.keywords.$seen)}
                    starred={Boolean(selected.keywords.$flagged)}
                    inTrash={folders.some(
                      (folder) =>
                        Boolean(selected.mailboxIds[folder.id]) && folder.role === "trash",
                    )}
                    labels={{
                      read: text.markRead,
                      unread: text.markUnread,
                      star: text.star,
                      unstar: text.unstar,
                      trash: text.moveToTrash,
                      restore: text.restoreToInbox,
                      confirmTrash: text.confirmTrash,
                      failed: text.mutationFailed,
                    }}
                  />
                )}
              </div>
              <dl className="mt-4 grid grid-cols-[auto_1fr] gap-x-3 gap-y-2 border-b pb-5 text-xs">
                <dt className="text-muted-foreground">{text.from}</dt>
                <dd className="break-all">
                  {selected.from
                    ?.map((address) =>
                      address.name ? `${address.name} <${address.email}>` : address.email,
                    )
                    .join(", ")}
                </dd>
                <dt className="text-muted-foreground">{text.date}</dt>
                <dd>
                  {new Intl.DateTimeFormat("en", {
                    dateStyle: "medium",
                    timeStyle: "short",
                    timeZone: "UTC",
                  }).format(new Date(selected.receivedAt))}
                </dd>
              </dl>
              {bodyUnavailable ? (
                <p className="mt-6 text-sm text-muted-foreground" role="status">
                  {text.bodyUnavailable}
                </p>
              ) : (
                <div className="mt-6 whitespace-pre-wrap break-words text-sm leading-7">
                  {body || selected.preview}
                </div>
              )}
              {content && content.attachments.length > 0 && (
                <section className="mt-6 border-t pt-4" aria-label={text.attachments}>
                  <h3 className="mb-3 text-sm font-medium">{text.attachments}</h3>
                  <ul className="grid gap-2 text-sm">
                    {content.attachments.map((part) => (
                      <li key={part.partId} className="min-w-0 break-words">
                        {canDownload && part.blobId ? (
                          <a
                            className="text-primary underline"
                            href={`/api/workspaces/${workspaceId}/mail/${accountId}/messages/${selected.id}/attachments/${encodeURIComponent(part.blobId)}`}
                            download
                          >
                            <span className="sr-only">{text.downloadAttachment} </span>
                            {part.name || text.attachmentUnnamed}
                          </a>
                        ) : (
                          <span>{part.name || text.attachmentUnnamed}</span>
                        )}
                        {part.size !== undefined && (
                          <span className="ml-2 text-xs text-muted-foreground">
                            {new Intl.NumberFormat("en", {
                              style: "unit",
                              unit: "byte",
                              unitDisplay: "short",
                            }).format(part.size)}
                          </span>
                        )}
                      </li>
                    ))}
                  </ul>
                  {!canDownload && (
                    <p className="mt-2 text-xs text-muted-foreground">
                      {text.attachmentUnavailable}
                    </p>
                  )}
                </section>
              )}
              {canReply && !selected.keywords.$draft && (
                <div className="mt-6 flex flex-wrap gap-4 border-t pt-4 text-sm">
                  <Link
                    className="text-primary underline"
                    href={`${base}/${accountId}/reply/${selected.id}`}
                  >
                    {text.reply}
                  </Link>
                  <Link
                    className="text-primary underline"
                    href={`${base}/${accountId}/reply-all/${selected.id}`}
                  >
                    {text.replyAll}
                  </Link>
                </div>
              )}
              {canCompose && content && selected.keywords.$draft && (
                <Link
                  className="mt-5 inline-block text-sm text-primary underline"
                  href={`${base}/${accountId}/compose/${selected.id}`}
                >
                  {text.editDraft}
                </Link>
              )}
            </article>
          ) : (
            <div className="flex min-h-72 flex-col items-center justify-center gap-3 text-muted-foreground">
              <Mail className="size-10 opacity-40" aria-hidden />
              <p className="text-sm">{text.selectMessage}</p>
            </div>
          )}
        </section>
      </div>
    </div>
  );
}
