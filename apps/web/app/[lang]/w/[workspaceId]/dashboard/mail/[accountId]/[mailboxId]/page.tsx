import { MailPage } from "@/components/mail-page";
export default function Page({
  params,
}: PageProps<"/[lang]/w/[workspaceId]/dashboard/mail/[accountId]/[mailboxId]">) {
  return <MailPage route={params} />;
}
