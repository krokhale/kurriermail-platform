import { DeliveryPage } from "@/components/delivery-page";
export default function Page({
  params,
}: PageProps<"/[lang]/w/[workspaceId]/dashboard/mail/[accountId]/delivery/[submissionId]">) {
  return <DeliveryPage route={params} />;
}
