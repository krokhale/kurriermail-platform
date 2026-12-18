"use client";
import { Checkbox, ReusableForm } from "@kurrier/ui/mantine";
import { assignAccountAccess, createMailAccount, createMailAddress } from "@/lib/actions/hosting";
import type { Dictionary } from "@/lib/i18n/dictionaries";
export function AccountForm({
  workspaceId,
  externalKey,
  dictionary,
}: {
  workspaceId: string;
  externalKey: string;
  dictionary: Dictionary["hosting"];
}) {
  return (
    <ReusableForm
      action={createMailAccount.bind(null, workspaceId)}
      fields={[
        { name: "externalKey", props: { type: "hidden", value: externalKey } },
        { name: "name", label: dictionary.displayName, props: { required: true, maxLength: 100 } },
      ]}
      submitButtonProps={{ submitLabel: dictionary.createAccount }}
    />
  );
}
export function AddressForm({
  workspaceId,
  externalKey,
  accounts,
  dictionary,
}: {
  workspaceId: string;
  externalKey: string;
  accounts: { id: string; displayName: string }[];
  dictionary: Dictionary["hosting"];
}) {
  return (
    <ReusableForm
      action={createMailAddress.bind(null, workspaceId)}
      fields={[
        { name: "externalKey", props: { type: "hidden", value: externalKey } },
        {
          kind: "select",
          name: "accountId",
          label: dictionary.account,
          options: accounts.map((account) => ({ value: account.id, label: account.displayName })),
          props: { required: true, defaultValue: accounts[0]?.id, allowDeselect: false },
        },
        { name: "email", label: dictionary.email, props: { required: true, type: "email" } },
      ]}
      submitButtonProps={{ submitLabel: dictionary.addAddress }}
    />
  );
}
function SendAsAddresses({
  name,
  addresses,
}: {
  name: string;
  addresses: { id: string; email: string }[];
}) {
  return (
    <div className="grid gap-2">
      {addresses.map((address) => (
        <Checkbox key={address.id} name={name} value={address.id} label={address.email} />
      ))}
    </div>
  );
}
export function GrantForm({
  workspaceId,
  accountId,
  members,
  addresses,
  dictionary,
}: {
  workspaceId: string;
  accountId: string;
  members: { id: string; name: string }[];
  addresses: { id: string; email: string }[];
  dictionary: Dictionary["hosting"];
}) {
  return (
    <ReusableForm
      action={assignAccountAccess.bind(null, workspaceId, accountId)}
      fields={[
        {
          kind: "select",
          name: "userId",
          label: dictionary.person,
          options: members.map((member) => ({ value: member.id, label: member.name })),
          props: { required: true, allowDeselect: false },
        },
        { kind: "custom", name: "read", component: Checkbox, props: { label: dictionary.read } },
        {
          kind: "custom",
          name: "modify",
          component: Checkbox,
          props: { label: dictionary.modify },
        },
        ...(addresses.length
          ? [
              {
                kind: "custom" as const,
                name: "sendAsAddressIds",
                label: dictionary.sendAs,
                component: SendAsAddresses,
                props: { addresses },
              },
            ]
          : []),
      ]}
      submitButtonProps={{ submitLabel: dictionary.save }}
    />
  );
}
