import { randomUUID } from "node:crypto";
import type { CollectionKind, DavObject } from "@kurrier/engine";
import { EngineError } from "@kurrier/engine";
import { WorkspaceError } from "@kurrier/workspaces";
import Link from "next/link";
import { notFound, redirect } from "next/navigation";
import { Suspense } from "react";
import { z } from "zod";
import { currentUser } from "@/lib/helpers/auth/session";
import { davContext } from "@/lib/helpers/dav/context";
import { getDictionary } from "@/lib/i18n/dictionaries";
import { CalendarView } from "./calendar-view";
import { CollectionForm } from "./collection-form";
import { CollectionUpdates } from "./collection-updates";
import { ContactsView } from "./contacts-view";

export type DavRoute = {
  workspaceId: string;
  collectionId?: string;
  objectId?: string;
  month?: string;
};
async function Content({
  route: pending,
  kind,
}: {
  route: Promise<DavRoute>;
  kind: CollectionKind;
}) {
  const route = await pending;
  const dictionary = await getDictionary();
  if (!(await currentUser())) redirect("/en/auth/sign-in");
  const section = kind === "calendar" ? "calendar" : "contacts";
  const text = dictionary[section];
  const base = `/en/w/${route.workspaceId}/dashboard/${section}`;
  try {
    const { engine, actor } = await davContext(route.workspaceId);
    const session = await engine.dav.session(actor);
    if (!session.capabilities[section])
      return (
        <section className="p-6">
          <h1 className="text-2xl font-semibold">{text.title}</h1>
          <p className="mt-4 text-muted-foreground">{dictionary.collections.unavailable}</p>
        </section>
      );
    const collections = await engine.dav.collections.list(actor, { kind, limit: 100 });
    const selectedId = route.collectionId ?? collections.list[0]?.id;
    if (selectedId && !z.uuid().safeParse(selectedId).success) notFound();
    const collection = selectedId ? await engine.dav.collections.get(actor, selectedId) : null;
    if (collection && collection.kind !== kind) notFound();
    // Intl locale presentation is not a route serializer.
    const monthParts = new Intl.DateTimeFormat("en", {
      year: "numeric",
      month: "2-digit",
      timeZone: collection?.timeZone ?? "UTC",
    }).formatToParts(new Date());
    const currentMonth = `${monthParts.find((p) => p.type === "year")?.value}-${monthParts.find((p) => p.type === "month")?.value}`;
    const selectedMonth = route.month ?? currentMonth;
    if (
      !/^\d{4}-(0[1-9]|1[0-2])$/.test(selectedMonth) ||
      Number(selectedMonth.slice(0, 4)) < 1900 ||
      Number(selectedMonth.slice(0, 4)) > 2200
    )
      notFound();
    const [year, index] = selectedMonth.split("-").map(Number);
    const start = new Date(Date.UTC(year, index - 1, 1) - 2 * 86400000).toISOString();
    const end = new Date(Date.UTC(year, index, 1) + 2 * 86400000).toISOString();
    const objects = collection
      ? await engine.dav.objects.list(actor, collection.id, {
          limit: 100,
          ...(kind === "calendar" ? { start, end } : {}),
        })
      : null;
    let selected: DavObject | null = null;
    if (route.objectId && route.objectId !== "new") {
      if (!collection || !z.uuid().safeParse(route.objectId).success) notFound();
      selected = await engine.dav.objects.get(actor, collection.id, route.objectId);
    } else if (kind === "addressbook" && !route.objectId) selected = objects?.list[0] ?? null;
    const { data: _raw, ...summary } = selected ?? {};
    return (
      <section className="flex h-[calc(100svh-3.5rem)] max-h-[calc(100svh-3.5rem)] min-h-0 flex-1 flex-col">
        <header className="flex flex-wrap items-center justify-between gap-3 border-b px-6 py-4">
          <div>
            <h1 className="text-xl font-semibold">{text.title}</h1>
            <p className="mt-1 text-sm text-muted-foreground">{text.description}</p>
          </div>
          {collection?.myRights.modify && (
            <Link
              className="rounded-lg bg-primary px-4 py-2 text-sm text-primary-foreground"
              href={`${base}/${collection.id}/${kind === "calendar" ? `${selectedMonth}/` : ""}new`}
            >
              {text.new}
            </Link>
          )}
        </header>
        <div className="flex flex-wrap items-center gap-3 border-b px-6 py-3">
          <nav className="flex flex-wrap gap-2" aria-label={dictionary.collections.choose}>
            {collections.list.map((item) => (
              <Link
                key={item.id}
                className={`rounded-md px-3 py-1.5 text-sm ${item.id === selectedId ? "bg-accent font-medium" : "text-muted-foreground"}`}
                href={`${base}/${item.id}`}
              >
                {item.name}
              </Link>
            ))}
          </nav>
          {collection && objects && (
            <CollectionUpdates
              workspaceId={route.workspaceId}
              collectionId={collection.id}
              state={objects.state}
              preserveDraft={Boolean(route.objectId || selected)}
              label={dictionary.collections.refresh}
              changedLabel={dictionary.collections.updatesAvailable}
            />
          )}
          <details className="ml-auto text-sm">
            <summary className="cursor-pointer text-muted-foreground">
              {kind === "calendar"
                ? dictionary.collections.createCalendar
                : dictionary.collections.createBook}
            </summary>
            <div className="mt-4 w-72 max-w-full">
              <CollectionForm
                workspaceId={route.workspaceId}
                id={randomUUID()}
                kind={kind}
                labels={dictionary.collections}
              />
            </div>
          </details>
        </div>
        {!collection ? (
          <div className="mx-auto w-full max-w-lg p-6">
            <p className="mb-6 text-muted-foreground">{dictionary.collections.empty}</p>
            <CollectionForm
              workspaceId={route.workspaceId}
              id={randomUUID()}
              kind={kind}
              labels={dictionary.collections}
            />
          </div>
        ) : kind === "calendar" ? (
          <CalendarView
            workspaceId={route.workspaceId}
            collection={collection}
            items={objects?.list ?? []}
            month={selectedMonth}
            selected={selected ? (summary as DavObject) : null}
            editing={Boolean(route.objectId)}
            newId={randomUUID()}
            dictionary={dictionary}
          />
        ) : (
          <ContactsView
            workspaceId={route.workspaceId}
            collection={collection}
            items={objects?.list ?? []}
            selected={selected ? (summary as DavObject) : null}
            editing={Boolean(route.objectId)}
            newId={randomUUID()}
            dictionary={dictionary}
          />
        )}
        {objects?.nextCursor && (
          <p className="border-t px-6 py-3 text-sm text-muted-foreground">
            {dictionary.collections.more}
          </p>
        )}
      </section>
    );
  } catch (error) {
    if (error instanceof WorkspaceError && error.code === "forbidden") notFound();
    if (error instanceof WorkspaceError && error.code === "invalid")
      return (
        <section className="p-6">
          <h1 className="text-2xl font-semibold">{text.title}</h1>
          <p className="mt-4 text-muted-foreground">{dictionary.workspace.syncPending}</p>
        </section>
      );
    if (error instanceof EngineError && [403, 404].includes(error.status) && route.collectionId)
      notFound();
    // Preserve Next's notFound control flow instead of turning it into an API error.
    if (error && typeof error === "object" && "digest" in error) throw error;
    return (
      <section className="p-6">
        <h1 className="text-2xl font-semibold">{text.title}</h1>
        <p className="mt-4 text-muted-foreground">{dictionary.collections.unavailable}</p>
      </section>
    );
  }
}
export function DavPage(props: { route: Promise<DavRoute>; kind: CollectionKind }) {
  return (
    <Suspense fallback={<div className="p-6" aria-busy="true" />}>
      <Content {...props} />
    </Suspense>
  );
}
