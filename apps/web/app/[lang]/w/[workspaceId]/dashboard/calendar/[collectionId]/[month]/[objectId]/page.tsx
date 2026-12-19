import { DavPage } from "@/components/dav-page";
export default function Page({
  params,
}: PageProps<"/[lang]/w/[workspaceId]/dashboard/calendar/[collectionId]/[month]/[objectId]">) {
  return <DavPage kind="calendar" route={params} />;
}
