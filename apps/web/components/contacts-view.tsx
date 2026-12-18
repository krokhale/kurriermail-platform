import type { Collection, DavObject } from "@kurrier/engine";
import { UserRound } from "lucide-react";
import Link from "next/link";
import type { Dictionary } from "@/lib/i18n/dictionaries";
import { ContactForm } from "./contact-form";
import { DavDelete } from "./dav-delete";
export function ContactsView({
  workspaceId,
  collection,
  items,
  selected,
  editing,
  newId,
  dictionary,
}: {
  workspaceId: string;
  collection: Collection;
  items: DavObject[];
  selected: DavObject | null;
  editing: boolean;
  newId: string;
  dictionary: Dictionary;
}) {
  const base = `/en/w/${workspaceId}/dashboard/contacts/${collection.id}`;
  const text = dictionary.contacts;
  const contact = selected?.contact;
  return (
    <div className="grid min-h-0 flex-1 md:grid-cols-[20rem_1fr]">
      <nav
        aria-label={text.title}
        className={`${editing ? "hidden" : "block"} overflow-y-auto border-r md:block`}
      >
        {items.length ? (
          [...items]
            .sort((a, b) => (a.contact?.fullName ?? "").localeCompare(b.contact?.fullName ?? ""))
            .map((item) => (
              <Link
                key={item.id}
                href={`${base}/${item.id}`}
                className={`flex items-center gap-3 border-b px-5 py-4 ${selected?.id === item.id ? "bg-accent" : "hover:bg-accent/50"}`}
              >
                <span className="flex size-10 shrink-0 items-center justify-center rounded-full bg-primary/10 text-primary">
                  <UserRound className="size-5" aria-hidden />
                </span>
                <span className="min-w-0">
                  <span className="block truncate text-sm font-medium">
                    {item.contact?.fullName}
                  </span>
                  <span className="block truncate text-xs text-muted-foreground">
                    {item.contact?.emails?.[0]?.value}
                  </span>
                </span>
              </Link>
            ))
        ) : (
          <p className="p-6 text-sm text-muted-foreground">{text.empty}</p>
        )}
      </nav>
      <div className={`${editing ? "block" : "hidden"} min-w-0 overflow-y-auto p-6 md:block`}>
        <Link className="mb-5 inline-block text-sm text-primary underline md:hidden" href={base}>
          {dictionary.collections.back}
        </Link>
        {selected ? (
          <>
            <div className="mb-6 flex items-start justify-between gap-4">
              <div>
                <h2 className="text-2xl font-semibold">{contact?.fullName}</h2>
                {contact?.birthday && (
                  <p className="mt-2 text-sm text-muted-foreground">
                    {text.birthday}: {contact.birthday}
                  </p>
                )}
              </div>
              {collection.myRights.modify && (
                <DavDelete
                  workspaceId={workspaceId}
                  collectionId={collection.id}
                  objectId={selected.id}
                  etag={selected.etag}
                  calendar={false}
                  labels={dictionary.collections}
                />
              )}
            </div>
            <div className="mb-6 space-y-2 text-sm">
              {Array.from(new Set(contact?.emails?.map((email) => email.value))).map((email) => (
                <p key={email}>
                  <a
                    className="break-all text-primary underline"
                    href={`mailto:${encodeURIComponent(email)}`}
                  >
                    {email}
                  </a>
                </p>
              ))}
              {Array.from(new Set(contact?.phones?.map((phone) => phone.value))).map((phone) => (
                <p key={phone} className="break-all">
                  {phone}
                </p>
              ))}
            </div>
          </>
        ) : (
          !editing && <p className="text-muted-foreground">{text.select}</p>
        )}
        {collection.myRights.modify && (editing || selected) && (!selected || selected.editable) ? (
          <div className="max-w-xl">
            <ContactForm
              key={selected?.etag ?? "new"}
              workspaceId={workspaceId}
              collectionId={collection.id}
              id={selected?.id ?? newId}
              item={selected}
              labels={text}
              common={dictionary.collections}
            />
            <p className="mt-4 text-xs text-muted-foreground">{text.otherValues}</p>
          </div>
        ) : (
          selected && (
            <>
              <p className="text-sm text-muted-foreground">
                {selected.editable
                  ? dictionary.collections.readOnly
                  : dictionary.collections.rawReadOnly}
              </p>
              <p className="mt-4 whitespace-pre-wrap text-sm">{contact?.note}</p>
            </>
          )
        )}
      </div>
    </div>
  );
}
