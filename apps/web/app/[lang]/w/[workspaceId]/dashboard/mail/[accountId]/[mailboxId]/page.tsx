import { MailPage } from "@/components/mail-page";
export default async function Page({
  params,
}: PageProps<"/[lang]/w/[workspaceId]/dashboard/mail/[accountId]/[mailboxId]">) {
  return <MailPage route={await params} />;
}
