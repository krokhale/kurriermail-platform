"use client";
import { Button, KurrierLogo } from "@kurrier/ui";
import {
  Sidebar,
  SidebarContent,
  SidebarFooter,
  SidebarGroup,
  SidebarGroupLabel,
  SidebarHeader,
  SidebarMenu,
  SidebarMenuButton,
  SidebarMenuItem,
  SidebarRail,
} from "@kurrier/ui/components/sidebar";
import { CalendarDays, ContactRound, LayoutDashboard, Mail, SunMoon, Users } from "lucide-react";
import Link from "next/link";
import { usePathname } from "next/navigation";
import { signOut } from "@/lib/actions/auth";
import type { Dictionary } from "@/lib/i18n/dictionaries";
export function AppSidebar({
  workspace,
  user,
  navigation,
  canManage,
}: {
  workspace: { id: string; name: string };
  user: { name: string };
  navigation: Dictionary["navigation"];
  canManage: boolean;
}) {
  const pathname = usePathname();
  const base = `/en/w/${workspace.id}/dashboard`;
  const items = [
    { path: base, label: navigation.overview, icon: LayoutDashboard },
    ...(canManage
      ? [{ path: `${base}/kurrier-mail`, label: navigation.kurrierMail, icon: Mail }]
      : []),
    { path: `${base}/members`, label: navigation.members, icon: Users },
  ];
  const tools = [
    { path: `${base}/mail`, label: navigation.mail, icon: Mail },
    { path: `${base}/contacts`, label: navigation.contacts, icon: ContactRound },
    { path: `${base}/calendar`, label: navigation.calendar, icon: CalendarDays },
  ];
  function toggleTheme() {
    const dark = !document.documentElement.classList.contains("dark");
    document.documentElement.classList.toggle("dark", dark);
    try {
      localStorage.setItem("kurriermail.mode", dark ? "dark" : "light");
    } catch {}
  }
  return (
    <Sidebar>
      <SidebarHeader className="border-b p-5">
        <Link href="/en/workspaces" className="flex min-w-0 items-center gap-3">
          <KurrierLogo size={38} aria-hidden />
          <span className="truncate text-lg font-semibold">{workspace.name}</span>
        </Link>
      </SidebarHeader>
      <SidebarContent>
        <SidebarGroup>
          <SidebarMenu>
            {tools.map((tool) => (
              <SidebarMenuItem key={tool.path}>
                <SidebarMenuButton
                  render={<Link href={tool.path} />}
                  isActive={pathname.startsWith(tool.path)}
                >
                  <tool.icon aria-hidden />
                  <span>{tool.label}</span>
                </SidebarMenuButton>
              </SidebarMenuItem>
            ))}
          </SidebarMenu>
        </SidebarGroup>
        <SidebarGroup>
          <SidebarGroupLabel>{navigation.platform}</SidebarGroupLabel>
          <SidebarMenu>
            {items.map((item) => (
              <SidebarMenuItem key={item.path}>
                <SidebarMenuButton
                  render={<Link href={item.path} />}
                  isActive={pathname === item.path}
                >
                  <item.icon aria-hidden />
                  <span>{item.label}</span>
                </SidebarMenuButton>
              </SidebarMenuItem>
            ))}
          </SidebarMenu>
        </SidebarGroup>
      </SidebarContent>
      <SidebarFooter className="border-t p-4">
        <div className="flex items-center justify-between gap-2">
          <span className="truncate text-sm">{user.name}</span>
          <Button variant="ghost" size="icon" aria-label={navigation.theme} onClick={toggleTheme}>
            <SunMoon aria-hidden />
          </Button>
        </div>
        <form action={signOut}>
          <Button type="submit" variant="ghost" className="w-full justify-start">
            {navigation.signOut}
          </Button>
        </form>
      </SidebarFooter>
      <SidebarRail />
    </Sidebar>
  );
}
