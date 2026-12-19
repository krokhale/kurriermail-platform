import { deliveryProgressSchema } from "@kurrier/engine/types";
import Link from "next/link";
import { Suspense } from "react";
import { mailContext } from "@/lib/helpers/mail/context";
import { listMailboxes } from "@/lib/helpers/mail/data";
import { getDictionary } from "@/lib/i18n/dictionaries";
import { DeliveryStatus } from "./delivery-status";
import { MailRefresh } from "./mail-refresh";

async function Content({
  route,
}: {
  route: Promise<{ workspaceId: string; accountId: string; submissionId: string }>;
}) {
  const { workspaceId, accountId, submissionId } = await route;
  const { engine, actor, session } = await mailContext(workspaceId);
  const labels = (await getDictionary()).mail;
  const submission = await engine.mail.submission(actor, session, accountId, submissionId);
  const sent = (await listMailboxes(engine, actor, session, accountId)).find(
    (folder) => folder.role === "sent",
  );
  return (
    <section className="mx-auto w-full max-w-2xl space-y-6 p-6 sm:p-10">
      <h1 className="text-2xl font-semibold">{labels.deliveryTitle}</h1>
      <DeliveryStatus
        key={`${submission.id}:${submission.kurrierDelivery.status}`}
        workspaceId={workspaceId}
        accountId={accountId}
        submissionId={submissionId}
        initial={deliveryProgressSchema.parse(submission.kurrierDelivery)}
        labels={labels}
      />
      <div className="flex items-center gap-5">
        <MailRefresh label={labels.checkStatus} />
        {sent && (
          <Link
            className="text-sm text-primary underline"
            href={`/en/w/${workspaceId}/dashboard/mail/${accountId}/${sent.id}`}
          >
            {labels.viewSent}
          </Link>
        )}
      </div>
      <p className="text-xs text-muted-foreground">
        {submission.kurrierDelivery.transport === "internal"
          ? labels.internalOnly
          : labels.developmentProviderOnly}
      </p>
    </section>
  );
}
export function DeliveryPage({
  route,
}: {
  route: Promise<{ workspaceId: string; accountId: string; submissionId: string }>;
}) {
  return (
    <Suspense fallback={<div aria-busy="true" className="p-8" />}>
      <Content route={route} />
    </Suspense>
  );
}
