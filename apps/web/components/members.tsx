"use client";
import { Button, ReusableForm } from "@kurrier/ui/mantine";
import { useState } from "react";
import { inviteMember, removeMember, revokeInvitation } from "@/lib/actions/workspaces";
import type { Dictionary } from "@/lib/i18n/dictionaries";
export function InviteMember({
  workspaceId,
  isOwner,
  dictionary,
}: {
  workspaceId: string;
  isOwner: boolean;
  dictionary: Dictionary["members"];
}) {
  const [link, setLink] = useState<string>();
  return (
    <section className="max-w-lg">
      <ReusableForm
        action={inviteMember.bind(null, workspaceId)}
        fields={[
          {
            name: "email",
            label: dictionary.email,
            props: { type: "email", required: true, autoComplete: "email" },
          },
          {
            kind: "select",
            name: "role",
            label: dictionary.role,
            options: [
              ...(isOwner ? [{ value: "admin", label: dictionary.admin }] : []),
              { value: "member", label: dictionary.member },
            ],
            props: { defaultValue: "member", required: true, allowDeselect: false },
          },
        ]}
        submitButtonProps={{ submitLabel: dictionary.invite }}
        onSuccess={(data: unknown) => {
          if (
            data &&
            typeof data === "object" &&
            "invitationUrl" in data &&
            typeof data.invitationUrl === "string"
          )
            setLink(data.invitationUrl);
        }}
      />
      {link && (
        <div className="mt-4 rounded-lg border p-4">
          <p className="text-sm">{dictionary.inviteReady}</p>
          <a className="mt-2 block break-all text-sm text-primary underline" href={link}>
            {link}
          </a>
        </div>
      )}
    </section>
  );
}
export function RemoveMember({
  workspaceId,
  memberId,
  dictionary,
}: {
  workspaceId: string;
  memberId: string;
  dictionary: Dictionary["members"];
}) {
  const [pending, setPending] = useState(false);
  const [failed, setFailed] = useState(false);
  return (
    <>
      <Button
        variant="subtle"
        color="red"
        size="xs"
        loading={pending}
        onClick={async () => {
          if (!confirm(dictionary.confirmRemove)) return;
          setPending(true);
          setFailed(false);
          try {
            await removeMember(workspaceId, memberId);
          } catch {
            setFailed(true);
          } finally {
            setPending(false);
          }
        }}
      >
        {dictionary.remove}
      </Button>
      {failed && <p role="alert">{dictionary.reconciliation}</p>}
    </>
  );
}
export function RevokeInvitation({
  workspaceId,
  invitationId,
  dictionary,
}: {
  workspaceId: string;
  invitationId: string;
  dictionary: Dictionary["members"];
}) {
  const [pending, setPending] = useState(false);
  return (
    <Button
      variant="subtle"
      size="xs"
      loading={pending}
      onClick={async () => {
        setPending(true);
        try {
          await revokeInvitation(workspaceId, invitationId);
        } finally {
          setPending(false);
        }
      }}
    >
      {dictionary.revoke}
    </Button>
  );
}
