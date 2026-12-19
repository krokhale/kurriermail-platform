import { DavPage } from "@/components/dav-page";
export default function Page({
  params,
}: PageProps<"/[lang]/w/[workspaceId]/dashboard/contacts/[collectionId]/[objectId]">) {
  return <DavPage kind="addressbook" route={params} />;
}
