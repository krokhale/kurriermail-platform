import { DavPage } from "@/components/dav-page";
export default function Page({ params }: PageProps<"/[lang]/w/[workspaceId]/dashboard/calendar">) {
  return <DavPage kind="calendar" route={params} />;
}
