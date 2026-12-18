"use client";
import { ReusableForm } from "@kurrier/ui/mantine";
import { createWorkspace } from "@/lib/actions/workspaces";
import type { Dictionary } from "@/lib/i18n/dictionaries";
export function WorkspaceForm({ dictionary }: { dictionary: Dictionary["workspace"] }) {
  return (
    <ReusableForm
      action={createWorkspace}
      fields={[
        {
          name: "name",
          label: dictionary.name,
          props: {
            required: true,
            placeholder: dictionary.namePlaceholder,
            maxLength: 100,
            autoComplete: "organization",
          },
        },
      ]}
      submitButtonProps={{ submitLabel: dictionary.create }}
    />
  );
}
