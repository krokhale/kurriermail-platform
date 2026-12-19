import { redirect } from "next/navigation";
import { Suspense } from "react";
import { InviteMember, RemoveMember, RevokeInvitation } from "@/components/members";
import { currentUser } from "@/lib/helpers/auth/session";
import { workspaceServices } from "@/lib/helpers/workspaces";
import { getDictionary } from "@/lib/i18n/dictionaries";

async function Members({ params }: PageProps<"/[lang]/w/[workspaceId]/dashboard/members">) {
  const user = await currentUser();
  if (!user) redirect("/en/auth/sign-in");
  const { workspaceId } = await params;
  const services = workspaceServices();
  const context = await services.membership(user.id, workspaceId);
  const members = await services.members(user.id, workspaceId);
  const admin = context.member.role !== "member";
  const invitations = admin ? await services.invitations(user.id, workspaceId) : [];
  const pending = admin ? await services.pendingOperations(user.id, workspaceId) : 0;
  const dictionary = await getDictionary();
  const text = dictionary.members;
  return (
    <section className="p-6 md:p-8">
      <h1 className="text-2xl font-semibold">{text.title}</h1>
      <p className="mt-2 max-w-2xl text-muted-foreground">{text.description}</p>
      {pending > 0 && (
        <p role="status" className="mt-4 text-sm text-muted-foreground">
          {text.reconciliation}
        </p>
      )}
      <div className="mt-8 overflow-x-auto">
        <table className="w-full text-left text-sm">
          <thead>
            <tr className="border-b">
              <th className="p-3">{text.email}</th>
              <th className="p-3">{text.role}</th>
              <th className="p-3">
                <span className="sr-only">{text.remove}</span>
              </th>
            </tr>
          </thead>
          <tbody>
            {members.map((member) => (
              <tr key={member.id} className="border-b">
                <td className="p-3">
                  <div className="font-medium">{member.name}</div>
                  <div className="text-muted-foreground">{member.email}</div>
                </td>
                <td className="p-3">{text[member.role]}</td>
                <td className="p-3 text-right">
                  {admin &&
                    member.role !== "owner" &&
                    (context.member.role === "owner" || member.role === "member") && (
                      <RemoveMember
                        workspaceId={workspaceId}
                        memberId={member.id}
                        dictionary={text}
                      />
                    )}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      {admin && (
        <div className="mt-10">
          <InviteMember
            workspaceId={workspaceId}
            isOwner={context.member.role === "owner"}
            dictionary={text}
          />
          {invitations.length > 0 && (
            <section className="mt-10">
              <h2 className="font-semibold">{text.pending}</h2>
              <ul className="mt-3 divide-y">
                {invitations.map((invitation) => (
                  <li
                    className="flex items-center justify-between gap-3 py-3 text-sm"
                    key={invitation.id}
                  >
                    <span>
                      {invitation.email} · {text[invitation.role]}
                    </span>
                    <RevokeInvitation
                      workspaceId={workspaceId}
                      invitationId={invitation.id}
                      dictionary={text}
                    />
                  </li>
                ))}
              </ul>
            </section>
          )}
        </div>
      )}
    </section>
  );
}
export default function Page(props: PageProps<"/[lang]/w/[workspaceId]/dashboard/members">) {
  return (
    <Suspense fallback={<div aria-busy="true" />}>
      <Members {...props} />
    </Suspense>
  );
}
