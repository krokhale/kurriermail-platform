"use client";
import {
  type DeliveryProgress,
  deliveryPending,
  deliveryProgressSchema,
} from "@kurrier/engine/types";
import { useEffect, useState } from "react";
import type { Dictionary } from "@/lib/i18n/dictionaries";
export function DeliveryStatus({
  workspaceId,
  accountId,
  submissionId,
  initial,
  labels,
}: {
  workspaceId: string;
  accountId: string;
  submissionId: string;
  initial: DeliveryProgress;
  labels: Dictionary["mail"];
}) {
  const [delivery, setDelivery] = useState(initial);
  const [exhausted, setExhausted] = useState(false);
  useEffect(() => {
    setDelivery(initial);
    setExhausted(false);
    if (!deliveryPending(initial)) return;
    let stopped = false,
      attempts = 0;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const controller = new AbortController();
    const poll = async () => {
      try {
        const response = await fetch(
          `/api/workspaces/${workspaceId}/mail/${accountId}/delivery/${submissionId}`,
          {
            cache: "no-store",
            signal: AbortSignal.any([controller.signal, AbortSignal.timeout(15000)]),
          },
        );
        if (response.status === 403 || response.status === 404) {
          stopped = true;
          window.location.reload();
          return;
        }
        if (response.ok) {
          const value: unknown = await response.json();
          const parsed = deliveryProgressSchema.safeParse(
            typeof value === "object" && value !== null && "delivery" in value
              ? value.delivery
              : null,
          );
          if (parsed.success) {
            if (!stopped) setDelivery(parsed.data);
            if (!deliveryPending(parsed.data)) return;
          }
        }
      } catch {
        /* A disconnected poll never sends or replays mail. */
      }
      if (stopped) return;
      if (++attempts >= 30) {
        setExhausted(true);
        return;
      }
      timer = setTimeout(poll, 2000);
    };
    timer = setTimeout(poll, 1000);
    return () => {
      stopped = true;
      controller.abort();
      clearTimeout(timer);
    };
  }, [workspaceId, accountId, submissionId, initial]);
  const text =
    delivery.transport === "internal"
      ? delivery.status === "delivered"
        ? labels.delivered
        : delivery.status === "failed"
          ? labels.deliveryFailed
          : labels.queued
      : {
          queued: labels.queuedForSending,
          dispatching: labels.dispatching,
          providerAccepted: labels.providerAccepted,
          delivered: labels.recipientAccepted,
          deliveryIssue: labels.recipientIssue,
          failed: labels.providerFailed,
          uncertain: labels.providerUncertain,
        }[delivery.status];
  return (
    <div className="space-y-4">
      <p role="status" className="rounded-xl border bg-card p-5 text-sm">
        {text}
      </p>
      {exhausted && <p className="text-sm text-muted-foreground">{labels.deliveryPending}</p>}
      {delivery.transport === "ses" && Object.keys(delivery.recipientResults).length > 0 && (
        <dl className="divide-y rounded-xl border bg-card px-5">
          {Object.entries(delivery.recipientResults).map(([email, result]) => (
            <div key={email} className="py-4 text-sm">
              <dt className="break-all font-medium">{email}</dt>
              <dd className="mt-2 space-y-1 text-xs text-muted-foreground">
                {result.smtpAcceptedAt && <p>{labels.recipientAcceptedFact}</p>}
                {result.bouncedAt && <p>{labels.recipientBounceFact}</p>}
                {result.complainedAt && <p>{labels.recipientComplaintFact}</p>}
                {result.delayedAt && <p>{labels.recipientDelayFact}</p>}
                {result.rejectedAt && <p>{labels.recipientRejectFact}</p>}
                {!result.smtpAcceptedAt &&
                  !result.bouncedAt &&
                  !result.complainedAt &&
                  !result.delayedAt &&
                  !result.rejectedAt && (
                    <p>
                      {delivery.status === "failed"
                        ? labels.recipientNoFeedbackFact
                        : labels.recipientPendingFact}
                    </p>
                  )}
              </dd>
            </div>
          ))}
        </dl>
      )}
    </div>
  );
}
