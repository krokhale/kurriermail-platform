# Outlook message/global attachment display limitation

During PR #19 qualification, Outlook for Mac 16.115 rendered the outer body of the synthetic `Batch2 Message Global` fixture but exposed no attachment controls on the final recheck. Apple Mail and Thunderbird 162.0 listed the same opaque `.eml` attachment. Other tested Outlook attachment paths, including byte-exact 2 MiB downloads, passed.

Independent protocol 41 passes on filesystem and local S3: advertised IMAP4rev1 uses the basic MESSAGE/GLOBAL BODYSTRUCTURE and preserves full/part/MIME bytes exactly, without inventing RFC822-only nested HEADER navigation. See the [qualification record](client-compatibility-followup.md). This does not establish the precise cause of Outlook’s native behavior or qualify access to this attachment in every build.

No MIME type or canonical message was rewritten to hide the display difference. SMTPUTF8 and IMAP4rev2 remain unadvertised. Wider native MIME permutations are follow-up work.
