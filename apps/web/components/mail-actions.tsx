"use client";
import { Button } from "@kurrier/ui";
import { Inbox, Mail, MailOpen, Star, Trash2 } from "lucide-react";
import { useRouter } from "next/navigation";
import { useState, useTransition } from "react";
import { mutateMessage } from "@/lib/actions/mail";
export type MessageActionLabels = {
  read: string;
  unread: string;
  star: string;
  unstar: string;
  trash: string;
  restore: string;
  confirmTrash: string;
  failed: string;
};
export function MailActions({
  workspaceId,
  accountId,
  mailboxId,
  emailId,
  seen,
  starred,
  inTrash,
  labels,
}: {
  workspaceId: string;
  accountId: string;
  mailboxId: string;
  emailId: string;
  seen: boolean;
  starred: boolean;
  inTrash: boolean;
  labels: MessageActionLabels;
}) {
  const router = useRouter();
  const [pending, start] = useTransition();
  const [failed, setFailed] = useState(false);
  function run(action: "read" | "unread" | "star" | "unstar" | "trash" | "restore") {
    if (action === "trash" && !confirm(labels.confirmTrash)) return;
    start(async () => {
      setFailed(false);
      const result = await mutateMessage(workspaceId, accountId, emailId, action);
      if (!result.success) {
        setFailed(true);
        return;
      }
      if (action === "trash")
        router.push(`/en/w/${workspaceId}/dashboard/mail/${accountId}/${mailboxId}`);
      if (action === "restore") router.push(`/en/w/${workspaceId}/dashboard/mail/${accountId}`);
      router.refresh();
    });
  }
  return (
    <div>
      <div className="flex gap-1">
        <Button
          variant="ghost"
          size="icon"
          disabled={pending}
          aria-label={seen ? labels.unread : labels.read}
          onClick={() => run(seen ? "unread" : "read")}
        >
          {seen ? <Mail aria-hidden /> : <MailOpen aria-hidden />}
        </Button>
        <Button
          variant="ghost"
          size="icon"
          disabled={pending}
          aria-label={starred ? labels.unstar : labels.star}
          onClick={() => run(starred ? "unstar" : "star")}
        >
          <Star className={starred ? "fill-primary text-primary" : ""} aria-hidden />
        </Button>
        <Button
          variant="ghost"
          size="icon"
          disabled={pending}
          aria-label={inTrash ? labels.restore : labels.trash}
          onClick={() => run(inTrash ? "restore" : "trash")}
        >
          {inTrash ? <Inbox aria-hidden /> : <Trash2 aria-hidden />}
        </Button>
      </div>
      {failed && (
        <p role="alert" className="mt-2 text-xs text-destructive">
          {labels.failed}
        </p>
      )}
    </div>
  );
}
