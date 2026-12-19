import { DavPage } from "@/components/dav-page";
export default function Page({ params }: PageProps<"/[lang]/w/[workspaceId]/dashboard/contacts">) {
  return <DavPage kind="addressbook" route={params} />;
}
