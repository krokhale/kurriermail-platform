"use client";
import type { Submission } from "@kurrier/engine";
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
  initial: Submission["kurrierDelivery"]["status"];
  labels: Dictionary["mail"];
}) {
  const [status, setStatus] = useState(initial);
  const [exhausted, setExhausted] = useState(false);
  useEffect(() => {
    if (initial !== "queued") return;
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
          if (
            typeof value === "object" &&
            value !== null &&
            "status" in value &&
            ["queued", "delivered", "failed"].includes(String(value.status))
          ) {
            const next = value.status as typeof status;
            if (!stopped) setStatus(next);
            if (next !== "queued") return;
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
  return (
    <p role="status" className="rounded-xl border bg-card p-5 text-sm">
      {status === "delivered"
        ? labels.delivered
        : status === "failed"
          ? labels.deliveryFailed
          : exhausted
            ? labels.deliveryPending
            : labels.queued}
    </p>
  );
}
