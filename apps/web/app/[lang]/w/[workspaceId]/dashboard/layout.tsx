import { SidebarInset, SidebarProvider, SidebarTrigger } from "@kurrier/ui/components/sidebar";
import { notFound, redirect } from "next/navigation";
import { Suspense } from "react";
import { z } from "zod";
import { AppSidebar } from "@/components/app-sidebar";
import { currentUser } from "@/lib/helpers/auth/session";
import { workspaceServices } from "@/lib/helpers/workspaces";
import { getDictionary } from "@/lib/i18n/dictionaries";

async function WorkspaceLayout({
  children,
  params,
}: LayoutProps<"/[lang]/w/[workspaceId]/dashboard">) {
  const user = await currentUser();
  if (!user) redirect("/en/auth/sign-in");
  const { workspaceId } = await params;
  if (!z.uuid().safeParse(workspaceId).success) notFound();
  const context = await workspaceServices()
    .membership(user.id, workspaceId)
    .catch(() => null);
  if (!context) notFound();
  const dictionary = await getDictionary();
  return (
    <SidebarProvider>
      <AppSidebar
        workspace={context.workspace}
        user={user}
        navigation={dictionary.navigation}
        canManage={context.member.role !== "member"}
      />
      <SidebarInset>
        <header className="flex h-14 shrink-0 items-center gap-3 border-b px-4">
          <SidebarTrigger aria-label={dictionary.navigation.toggleSidebar} />
          <span className="text-sm text-muted-foreground">{context.workspace.name}</span>
        </header>
        <div className="flex min-h-0 flex-1 flex-col">{children}</div>
      </SidebarInset>
    </SidebarProvider>
  );
}
export default function Layout(props: LayoutProps<"/[lang]/w/[workspaceId]/dashboard">) {
  return (
    <Suspense fallback={<div className="min-h-svh bg-background" aria-busy="true" />}>
      <WorkspaceLayout {...props} />
    </Suspense>
  );
}
