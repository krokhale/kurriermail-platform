import { ComposePage } from "@/components/compose-page";
export default function Page({
  params,
}: PageProps<"/[lang]/w/[workspaceId]/dashboard/mail/[accountId]/compose/[draftId]">) {
  return <ComposePage route={params} />;
}
