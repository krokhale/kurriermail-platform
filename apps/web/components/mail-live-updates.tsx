"use client";
import { useRouter } from "next/navigation";
import { useEffect } from "react";

export function MailLiveUpdates({ workspaceId }: { workspaceId: string }) {
  const router = useRouter();
  useEffect(() => {
    const source = new EventSource(`/api/workspaces/${workspaceId}/mail/events`);
    let scheduled: ReturnType<typeof setTimeout> | undefined;
    const reconcile = () => {
      if (scheduled) return;
      scheduled = setTimeout(() => {
        scheduled = undefined;
        router.refresh();
      }, 400);
    };
    source.addEventListener("change", reconcile);
    source.addEventListener("error", reconcile);
    const visible = () => {
      if (document.visibilityState === "visible") reconcile();
    };
    document.addEventListener("visibilitychange", visible);
    return () => {
      source.close();
      clearTimeout(scheduled);
      document.removeEventListener("visibilitychange", visible);
    };
  }, [workspaceId, router]);
  return null;
}
