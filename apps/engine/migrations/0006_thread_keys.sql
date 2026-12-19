-- Published Email/thread identifiers stay immutable. Keys reserve missing ancestors
-- and deliberately outlive the last Email in a thread; retired IDs are not reused.
CREATE FUNCTION engine_thread_subject(value TEXT) RETURNS TEXT
LANGUAGE SQL IMMUTABLE PARALLEL SAFE AS $$
    SELECT translate(regexp_replace(regexp_replace(coalesce(value,''),
        E'^[ \\t\\r\\n\\f]*((re|fw|fwd)[ \\t\\r\\n\\f]*:[ \\t\\r\\n\\f]*)+', '', 'i'),
        E'[ \\t\\r\\n\\f]', '', 'g'),
        'ABCDEFGHIJKLMNOPQRSTUVWXYZ','abcdefghijklmnopqrstuvwxyz')
$$;
CREATE TABLE engine_thread_keys (
    account_id UUID NOT NULL REFERENCES engine_accounts(id),
    subject_hash TEXT NOT NULL CHECK(subject_hash ~ '^[a-f0-9]{64}$'),
    message_hash TEXT NOT NULL CHECK(message_hash ~ '^[a-f0-9]{64}$'),
    thread_id UUID NOT NULL,
    PRIMARY KEY(account_id,subject_hash,message_hash)
);
CREATE INDEX engine_emails_thread ON engine_emails(account_id,thread_id,received_at,id);

-- Seed the old preview's singleton groups without relabeling any existing Email.
-- Own Message-ID wins over a reservation; remaining collisions use stable order.
INSERT INTO engine_thread_keys(account_id,subject_hash,message_hash,thread_id)
SELECT DISTINCT ON (account_id,subject_hash,message_hash) account_id,subject_hash,message_hash,thread_id
FROM (
    SELECT e.account_id, encode(sha256(convert_to(engine_thread_subject(e.parsed->>'subject'),'UTF8')),'hex') AS subject_hash,
           encode(sha256(convert_to(k.value,'UTF8')),'hex') AS message_hash,
           e.thread_id,e.received_at,e.id,h.priority
    FROM engine_emails e
    CROSS JOIN (VALUES ('messageId',0),('references',1),('inReplyTo',2)) h(field,priority)
    CROSS JOIN LATERAL jsonb_array_elements_text(
        CASE WHEN jsonb_typeof(e.parsed->h.field)='array' THEN e.parsed->h.field ELSE '[]'::jsonb END
    ) k(value)
    WHERE length(k.value) BETWEEN 3 AND 998 AND k.value ~ '^[!-~]+@[!-~]+$'
      AND k.value !~ '[<>(),;:"\\]' AND k.value NOT LIKE '%@%@%'
) seeded
ORDER BY account_id,subject_hash,message_hash,priority,received_at,id;
