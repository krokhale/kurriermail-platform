"use client";
import type { Identity, PreparedReply } from "@kurrier/engine";
import { ReusableForm, ReusableFormButton } from "@kurrier/ui/mantine";
import { useRouter } from "next/navigation";
import { useRef, useState } from "react";
import { saveDraft, sendDraft } from "@/lib/actions/compose";
import type { Email } from "@/lib/helpers/mail/data";
import type { Dictionary } from "@/lib/i18n/dictionaries";

export function ComposeForm({
  workspaceId,
  accountId,
  draftsId,
  sentId,
  state,
  mutationId,
  sendMutationId,
  item,
  prepared,
  externalDelivery,
  identities,
  labels,
  common,
}: {
  workspaceId: string;
  accountId: string;
  draftsId: string;
  sentId: string;
  state: string;
  mutationId: string;
  sendMutationId: string;
  item: Email | null;
  prepared: PreparedReply | null;
  externalDelivery: boolean;
  identities: Identity[];
  labels: Dictionary["mail"];
  common: Dictionary["common"];
}) {
  const router = useRouter();
  const [intent] = useState({
    mutationId,
    sendMutationId,
    state,
    replaceId: item?.id ?? null,
    identities,
    replyHeaders: {
      ...(item?.inReplyTo || prepared ? { inReplyTo: item?.inReplyTo ?? prepared?.inReplyTo } : {}),
      ...(item?.references || prepared
        ? { references: item?.references ?? prepared?.references }
        : {}),
    },
  });
  const [mode, setMode] = useState<"idle" | "saving" | "saveUnknown" | "sending" | "sendUnknown">(
    "idle",
  );
  const locked = mode !== "idle";
  const [dirty, setDirty] = useState(false);
  const frozen = useRef<FormData | null>(null);
  const base = `/en/w/${workspaceId}/dashboard/mail/${accountId}`;
  const identity =
    intent.identities.find(
      (value) => value.email.toLowerCase() === item?.from?.[0]?.email.toLowerCase(),
    ) ?? intent.identities[0];
  const body =
    item?.textBody?.map((part) => item.bodyValues?.[part.partId]?.value ?? "").join("\n\n") ?? "";
  return (
    <div className="grid gap-6">
      <p className="text-sm text-muted-foreground">
        {externalDelivery ? labels.developmentProviderOnly : labels.internalOnly}
      </p>
      <ReusableForm
        action={async (previous, data) => {
          frozen.current ??= data;
          setMode("saving");
          try {
            const result = await saveDraft(
              workspaceId,
              accountId,
              draftsId,
              intent.mutationId,
              intent.state,
              intent.replaceId,
              intent.identities,
              intent.replyHeaders,
              previous,
              frozen.current,
            );
            if (result.data?.uncertain) setMode("saveUnknown");
            else if (!result.success) {
              setMode("idle");
              frozen.current = null;
            }
            return result;
          } catch {
            setMode("saveUnknown");
            return { error: labels.uncertain };
          }
        }}
        onChange={() => setDirty(true)}
        onSuccess={(data) => {
          if (data?.id) router.push(`${base}/compose/${data.id}`);
        }}
        fields={[
          {
            kind: "select",
            name: "identityId",
            label: labels.from,
            options: intent.identities.map((value) => ({ value: value.id, label: value.email })),
            props: {
              defaultValue: identity.id,
              required: true,
              allowDeselect: false,
              disabled: locked,
            },
          },
          ...(["to", "cc", "bcc"] as const).map((name) => ({
            name,
            label: labels[name],
            props: {
              defaultValue:
                (item?.[name] ?? (name !== "bcc" ? prepared?.[name] : []))
                  ?.map((value) => value.email)
                  .join(", ") ?? "",
              maxLength: 8192,
              disabled: locked,
            },
          })),
          {
            name: "subject",
            label: labels.subject,
            props: {
              defaultValue: item?.subject ?? prepared?.subject ?? "",
              maxLength: 500,
              disabled: locked,
            },
          },
          {
            kind: "textarea",
            name: "body",
            label: labels.message,
            props: { defaultValue: body, minRows: 12, maxLength: 32768, disabled: locked },
          },
        ]}
        submitButtonProps={{
          submitLabel: mode === "saveUnknown" ? labels.retrySave : labels.saveDraft,
          buttonProps: { disabled: mode === "sending" || mode === "sendUnknown" },
        }}
      />
      {item && (
        <div className="border-t pt-5">
          <p className="mb-3 text-sm text-muted-foreground">
            {dirty ? labels.saveBeforeSend : labels.savedDraftNotice}
          </p>
          <ReusableFormButton
            label={labels.sendSavedDraft}
            buttonProps={{ disabled: dirty || mode === "saving" || mode === "saveUnknown" }}
            action={async (previous, data) => {
              setMode("sending");
              try {
                const result = await sendDraft(
                  workspaceId,
                  accountId,
                  item.id,
                  identity.id,
                  draftsId,
                  sentId,
                  intent.sendMutationId,
                  previous,
                  data,
                );
                if (result.data?.uncertain) setMode("sendUnknown");
                else if (!result.success) setMode("idle");
                return result;
              } catch {
                setMode("sendUnknown");
                return { error: labels.uncertain };
              }
            }}
            onSuccess={(data) => {
              if (data?.id) router.push(`${base}/delivery/${data.id}`);
            }}
          />
        </div>
      )}
      <p className="text-xs text-muted-foreground">{labels.addressHelp}</p>
      <a href={base} className="text-sm text-primary underline">
        {common.back}
      </a>
    </div>
  );
}
