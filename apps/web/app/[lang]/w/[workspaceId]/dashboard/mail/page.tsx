import { MailPage } from "@/components/mail-page";
export default function Page({ params }: PageProps<"/[lang]/w/[workspaceId]/dashboard/mail">) {
  return <MailPage route={params} />;
}
