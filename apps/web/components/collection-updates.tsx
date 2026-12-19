"use client";
import { Button } from "@kurrier/ui";
import { RefreshCw } from "lucide-react";
import { useRouter } from "next/navigation";
import { useEffect, useState, useTransition } from "react";
export function CollectionUpdates({
  workspaceId,
  collectionId,
  state,
  preserveDraft,
  label,
  changedLabel,
}: {
  workspaceId: string;
  collectionId: string;
  state: string;
  preserveDraft: boolean;
  label: string;
  changedLabel: string;
}) {
  const router = useRouter();
  const [changedState, setChangedState] = useState<string>();
  const [pending, start] = useTransition();
  useEffect(() => {
    const abort = new AbortController();
    let busy = false;
    async function check() {
      if (document.visibilityState !== "visible" || busy) return;
      busy = true;
      try {
        const query = new URLSearchParams({ sinceState: state });
        const response = await fetch(
          `/api/workspaces/${workspaceId}/collections/${collectionId}/changes?${query}`,
          { cache: "no-store", signal: abort.signal },
        );
        if ([401, 403, 404].includes(response.status)) {
          router.refresh();
          return;
        }
        if (!response.ok) return;
        const result: unknown = await response.json();
        if (
          result &&
          typeof result === "object" &&
          "changed" in result &&
          result.changed === true
        ) {
          if (preserveDraft) setChangedState(state);
          else router.refresh();
        }
      } catch {
        /* A later poll/reconnect reconciles without changing a draft. */
      } finally {
        busy = false;
      }
    }
    const interval = setInterval(() => void check(), 30_000);
    const visible = () => void check();
    document.addEventListener("visibilitychange", visible);
    return () => {
      abort.abort();
      clearInterval(interval);
      document.removeEventListener("visibilitychange", visible);
    };
  }, [workspaceId, collectionId, state, preserveDraft, router]);
  return (
    <Button variant="ghost" disabled={pending} onClick={() => start(() => router.refresh())}>
      <RefreshCw className={pending ? "animate-spin" : ""} aria-hidden />
      <span>{changedState === state ? changedLabel : label}</span>
    </Button>
  );
}
