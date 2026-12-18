# Private local backup and recovery

`mail-engine backup NEW_DESTINATION` takes a consistent SQLite online-backup snapshot of the configured profile, then copies every immutable blob referenced by its messages, captured submissions and DAV objects. Because the prototype has no garbage collector and blobs are immutable, later mailbox writes do not change that snapshot's required bytes. Missing/corrupt/unavailable objects fail the operation; no incomplete snapshot is published. Unreferenced orphan objects are deliberately excluded and remain in the source.

The private version-1 directory contains metadata.sqlite, blobs/ and manifest.json. The manifest records database and object sizes/SHA-256 checksums, not credentials or machine paths. The database does contain account password hashes, addresses and mailbox/submission data: protect the **entire backup as sensitive data**, outside Git. Checksums detect corruption, not a forged backup from an attacker. No encryption or offsite upload is implied.

```sh
# MAIL_ENGINE_DATA and the original backend profile must already be configured.
mail-engine backup /private/owned-directory/snapshot-001
mail-engine verify-backup /private/owned-directory/snapshot-001
mail-engine restore-filesystem /private/owned-directory/snapshot-001 /private/owned-directory/new-restored-profile
```

Restore/verification do not open the configured source profile or discover storage credentials. Restore accepts only a complete supported snapshot into a **new destination**. It verifies file kinds, hashes, object/reference agreement, SQLite integrity/foreign keys and the supported table set; views/triggers, unexpected files, symlinks, corruption and destination overwrite are rejected. Files are copied/verified again before publication. The caller must use a trusted private backup and parent directory; this is not a sandbox for hostile backups or concurrently attacker-controlled filesystem ancestors.

The explicit restore target is filesystem, including when the snapshot originated in local S3. Only the new copy's backend identity changes; the source database and snapshot remain unchanged. Principals, folders, subscriptions, UIDVALIDITY/UIDNEXT, message bytes/flags, capture receipts and reply states, plus DAV collections/properties/grants/objects/sync history are preserved. RESTORE-RECEIPT.json records the source metadata checksum and explicit target backend. This is an independent recovery profile, not an in-place migration or live cutover.

Staging directories/files use 0700/0600. Completed files/directories are fsynced, then publication uses an atomic no-replace rename (macOS RENAME_EXCL; Linux RENAME_NOREPLACE). The Mac primitive has runtime coverage, including a racing empty destination; the Linux branch is not runtime-validated here. A process crash may leave a private staging directory. A failure after final rename, such as parent-directory fsync failure, may leave a complete final destination even when the command reports an error; inspect/verify it rather than retrying with overwrite. No command deletes or replaces the source or an existing destination.

Development limits: 16 MiB per object, 512 MiB metadata, 100,000 referenced objects and 16 MiB manifest. This is a sequential bounded snapshot, not incremental backup, retention, encryption, object versioning, geo-replication, hardware power-loss testing or production disaster recovery. Restoring requires enough local space for all referenced bytes. Future schema changes require an explicit snapshot version/compatibility decision.

Validation uses disposable stores, independent TLS clients and the real local S3 fixture. It includes restore with the original S3 endpoint unavailable, exact table/UID/flag/receipt preservation, corruption/missing-object/symlink negatives, existing-destination protection, atomic publication collision and a snapshot during ongoing appends. Local snapshots are one recovery gate, not approval to deploy or migrate customer mail.

Snapshots preserve the independent `subscriptions` table introduced by the client compatibility milestone. Verification/restore also accepts the previous table set; opening a restored legacy profile migrates its folder subscription flags exactly once. No source backup is modified.

DAV snapshots include all four DAV tables and their referenced immutable resources. Restoring an earlier supported mail-only snapshot initializes empty DAV tables when opened. Both DAV backends have independent snapshot/restore tests; disabling a shared collection owner and every remaining grant/tombstone are preserved exactly.

The DAV compatibility extension adds `dav_grants.props` for personal shared-calendar preferences. Opening an earlier DAV database adds this column with an empty JSON object; existing grants/resources/sync versions remain intact. SQLite snapshots preserve the column and its contents. Tests cover opening a legacy grants table and an independent portable snapshot/restore containing nonempty member preferences. Take a verified backup before upgrading a persistent development profile.
