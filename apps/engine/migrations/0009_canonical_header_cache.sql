-- No existing Email is rewritten or stamped by this migration.
ALTER TABLE engine_emails
 ADD COLUMN header_cache_format SMALLINT NOT NULL DEFAULT 0 CHECK(header_cache_format BETWEEN 0 AND 2),
 ADD COLUMN header_operational_facts JSONB,
 ADD COLUMN sent_at_sort_seconds BIGINT,
 ADD COLUMN sent_at_sort_nanos INTEGER CHECK(sent_at_sort_nanos BETWEEN 0 AND 1999999999),
 ADD COLUMN reply_parent_context JSONB,
 ADD COLUMN header_cache_fingerprint BYTEA CHECK(octet_length(header_cache_fingerprint)=32),
 ADD CHECK((sent_at_sort_seconds IS NULL)=(sent_at_sort_nanos IS NULL)),
 ADD CHECK(sent_at_sort_nanos IS NULL OR sent_at_sort_nanos<1000000000 OR ((sent_at_sort_seconds%60)+60)%60=59);

CREATE FUNCTION engine_header_conveniences_v2(parsed JSONB) RETURNS JSONB
LANGUAGE SQL IMMUTABLE PARALLEL SAFE AS $$
 SELECT COALESCE(jsonb_object_agg(entry.key,entry.value),'{}'::jsonb)
 FROM jsonb_each(parsed) AS entry
 WHERE entry.key=ANY(ARRAY['subject','from','to','cc','bcc','replyTo','sender','messageId','inReplyTo','references','sentAt'])
$$;

-- Exact legacy modern-ID validator, not the canonical obsolete-header decoder.
CREATE FUNCTION engine_operational_message_id_v1(value TEXT) RETURNS BOOLEAN
LANGUAGE plpgsql IMMUTABLE STRICT PARALLEL SAFE AS $$
DECLARE at INTEGER; lhs TEXT; rhs TEXT; item INTEGER;
 atom TEXT := '^[A-Za-z0-9!#$%&''*+/=?^_`{|}~-]+([.][A-Za-z0-9!#$%&''*+/=?^_`{|}~-]+)*$';
BEGIN
 IF octet_length(value)>998 THEN RETURN false; END IF;
 at:=strpos(value,'@');
 IF at=0 THEN RETURN false; END IF;
 lhs:=left(value,at-1); rhs:=substr(value,at+1);
 IF lhs !~ atom THEN RETURN false; END IF;
 IF rhs ~ atom THEN RETURN true; END IF;
 IF length(rhs)<=2 OR left(rhs,1)!='[' OR right(rhs,1)!=']' THEN RETURN false; END IF;
 FOR item IN 2..length(rhs)-1 LOOP
  IF NOT(ascii(substr(rhs,item,1)) BETWEEN 33 AND 90 OR ascii(substr(rhs,item,1)) BETWEEN 94 AND 126) THEN RETURN false; END IF;
 END LOOP;
 RETURN true;
END;
$$;

CREATE FUNCTION engine_header_operational_facts_v1(parsed JSONB) RETURNS JSONB
LANGUAGE plpgsql IMMUTABLE PARALLEL SAFE AS $$
DECLARE field TEXT; value TEXT; subject TEXT; first_id TEXT; hashes JSONB:='[]'::jsonb;
BEGIN
 subject:=CASE WHEN jsonb_typeof(parsed->'subject')='string' THEN parsed->>'subject' ELSE '' END;
 FOREACH field IN ARRAY ARRAY['references','inReplyTo','messageId'] LOOP
  FOR value IN SELECT item #>> '{}' FROM jsonb_array_elements(
   CASE WHEN jsonb_typeof(parsed->field)='array' THEN parsed->field ELSE '[]'::jsonb END) WITH ORDINALITY AS x(item,position)
   WHERE jsonb_typeof(item)='string' AND engine_operational_message_id_v1(item #>> '{}') ORDER BY position LIMIT 100 LOOP
   hashes:=hashes||jsonb_build_array(encode(sha256(convert_to(value,'UTF8')),'hex'));
  END LOOP;
 END LOOP;
 IF jsonb_typeof(parsed->'messageId')='array' AND jsonb_typeof(parsed->'messageId'->0)='string' THEN
  value:=parsed->'messageId'->>0;
  IF engine_operational_message_id_v1(value) THEN first_id:=value; END IF;
 END IF;
 RETURN jsonb_build_object('version',1,'subjectHash',encode(sha256(convert_to(engine_thread_subject(subject),'UTF8')),'hex'),
  'orderedMessageHashes',hashes,'draftMessageId',first_id);
END;
$$;

CREATE FUNCTION engine_legacy_sent_at_seconds_v1(value JSONB) RETURNS BIGINT
LANGUAGE SQL STABLE STRICT PARALLEL SAFE AS $$
 SELECT CASE WHEN jsonb_typeof(value)='string' AND octet_length(value #>> '{}')=20 THEN
  CASE WHEN value #>> '{}' ~ '^[0-9]{4}-(0[1-9]|1[0-2])-(0[1-9]|[12][0-9]|3[01])T([01][0-9]|2[0-3]):[0-5][0-9]:[0-5][0-9]Z$'
   AND substring(value #>> '{}',1,4) BETWEEN '0001' AND '9999' THEN
   CASE WHEN pg_input_is_valid(value #>> '{}','timestamp with time zone')
    THEN extract(epoch FROM (value #>> '{}')::timestamptz)::bigint ELSE NULL END
   ELSE NULL END ELSE NULL END
$$;

CREATE FUNCTION engine_header_cache_fingerprint_v2(id UUID,account UUID,blob_hash TEXT,size BIGINT,thread UUID,
 format SMALLINT,parsed JSONB,facts JSONB,seconds BIGINT,nanos INTEGER,context JSONB) RETURNS BYTEA
LANGUAGE SQL IMMUTABLE PARALLEL SAFE AS $$
 SELECT sha256(jsonb_send(jsonb_build_array('kurriermail/header-cache/v2',id,account,blob_hash,size,thread,format,
  engine_header_conveniences_v2(parsed),facts,seconds,nanos,context)))
$$;

CREATE FUNCTION engine_header_cache_guard_v2() RETURNS TRIGGER
LANGUAGE plpgsql AS $$
DECLARE field TEXT; item JSONB; address JSONB; facts JSONB; context JSONB;
BEGIN
 -- Preserve existing NOT NULL/object CHECK errors instead of normalizing or
 -- shadowing them with a new trigger error. Neither form can pass constraints.
 IF jsonb_typeof(NEW.parsed) IS DISTINCT FROM 'object' THEN RETURN NEW; END IF;
 IF TG_OP='UPDATE' THEN
  IF ROW(NEW.id,NEW.account_id,NEW.blob_hash,NEW.size,NEW.thread_id) IS DISTINCT FROM ROW(OLD.id,OLD.account_id,OLD.blob_hash,OLD.size,OLD.thread_id) THEN
   RAISE EXCEPTION 'immutable Email source';
  END IF;
  IF OLD.header_cache_format>0 THEN
   IF NEW.header_cache_format<OLD.header_cache_format OR NEW.header_operational_facts IS DISTINCT FROM OLD.header_operational_facts OR NEW.reply_parent_context IS DISTINCT FROM OLD.reply_parent_context THEN
    RAISE EXCEPTION 'immutable header facts';
   END IF;
   IF NEW.header_cache_format=OLD.header_cache_format AND
    ROW(engine_header_conveniences_v2(NEW.parsed),NEW.sent_at_sort_seconds,NEW.sent_at_sort_nanos) IS DISTINCT FROM
    ROW(engine_header_conveniences_v2(OLD.parsed),OLD.sent_at_sort_seconds,OLD.sent_at_sort_nanos) THEN
    RAISE EXCEPTION 'immutable stamped header projection';
   END IF;
  ELSIF NEW.header_cache_format=0 THEN
   IF engine_header_conveniences_v2(NEW.parsed) IS DISTINCT FROM engine_header_conveniences_v2(OLD.parsed) THEN
    RAISE EXCEPTION 'unstamped header writer';
   END IF;
  ELSIF NEW.header_cache_format!=2 OR NEW.header_operational_facts IS DISTINCT FROM engine_header_operational_facts_v1(OLD.parsed) OR NEW.reply_parent_context IS NOT NULL THEN
   RAISE EXCEPTION 'invalid initial header stamp';
  END IF;
 ELSIF NEW.header_cache_format=0 THEN RAISE EXCEPTION 'header stamp required';
 END IF;
 IF NEW.header_cache_format=0 THEN
  IF NEW.header_operational_facts IS NOT NULL OR NEW.sent_at_sort_seconds IS NOT NULL OR NEW.reply_parent_context IS NOT NULL OR NEW.header_cache_fingerprint IS NOT NULL THEN
   RAISE EXCEPTION 'invalid unstamped fields';
  END IF;
  RETURN NEW;
 END IF;
 facts:=NEW.header_operational_facts;
 IF jsonb_typeof(facts) IS DISTINCT FROM 'object' OR NOT(facts ?& ARRAY['version','subjectHash','orderedMessageHashes','draftMessageId'])
  OR facts-ARRAY['version','subjectHash','orderedMessageHashes','draftMessageId']!='{}'::jsonb
  OR facts->'version' IS DISTINCT FROM '1'::jsonb OR jsonb_typeof(facts->'subjectHash') IS DISTINCT FROM 'string'
  OR facts->>'subjectHash' !~ '^[a-f0-9]{64}$' OR jsonb_typeof(facts->'orderedMessageHashes') IS DISTINCT FROM 'array' THEN
  RAISE EXCEPTION 'invalid operational facts';
 END IF;
 IF jsonb_array_length(facts->'orderedMessageHashes')>300 THEN RAISE EXCEPTION 'operational facts limit'; END IF;
 FOR item IN SELECT value FROM jsonb_array_elements(facts->'orderedMessageHashes') LOOP
  IF jsonb_typeof(item)!='string' OR item #>> '{}' !~ '^[a-f0-9]{64}$' THEN RAISE EXCEPTION 'invalid operational hash'; END IF;
 END LOOP;
 IF facts->'draftMessageId'!='null'::jsonb AND (jsonb_typeof(facts->'draftMessageId')!='string' OR NOT engine_operational_message_id_v1(facts->>'draftMessageId')) THEN
  RAISE EXCEPTION 'invalid operational draft ID';
 END IF;
 IF NEW.header_cache_format=1 THEN
  IF NEW.sent_at_sort_seconds IS NOT NULL OR NEW.reply_parent_context IS NOT NULL THEN RAISE EXCEPTION 'legacy copy fields'; END IF;
 ELSE
  IF NOT(NEW.parsed ?& ARRAY['subject','from','to','cc','bcc','replyTo','sender','messageId','inReplyTo','references','sentAt']) THEN RAISE EXCEPTION 'canonical fields required'; END IF;
  FOREACH field IN ARRAY ARRAY['subject','sentAt'] LOOP
   IF jsonb_typeof(NEW.parsed->field) NOT IN ('null','string') THEN RAISE EXCEPTION 'canonical scalar shape'; END IF;
  END LOOP;
  IF (NEW.parsed->'sentAt'='null'::jsonb) IS DISTINCT FROM (NEW.sent_at_sort_seconds IS NULL) THEN RAISE EXCEPTION 'canonical date tuple'; END IF;
  FOREACH field IN ARRAY ARRAY['messageId','inReplyTo','references','from','to','cc','bcc','replyTo','sender'] LOOP
   IF NEW.parsed->field='null'::jsonb THEN CONTINUE; END IF;
   IF jsonb_typeof(NEW.parsed->field)!='array' THEN RAISE EXCEPTION 'canonical array shape'; END IF;
   FOR item IN SELECT value FROM jsonb_array_elements(NEW.parsed->field) LOOP
    IF field=ANY(ARRAY['messageId','inReplyTo','references']) THEN
     IF jsonb_typeof(item)!='string' THEN RAISE EXCEPTION 'canonical ID shape'; END IF;
    ELSIF jsonb_typeof(item)!='object' OR NOT(item ?& ARRAY['name','email']) OR item-ARRAY['name','email']!='{}'::jsonb
     OR jsonb_typeof(item->'email') IS DISTINCT FROM 'string' OR jsonb_typeof(item->'name') NOT IN ('null','string') THEN
     RAISE EXCEPTION 'canonical address shape';
    END IF;
   END LOOP;
  END LOOP;
 END IF;
 context:=NEW.reply_parent_context;
 IF context IS NOT NULL THEN
  IF jsonb_typeof(context)!='object' OR NOT(context ?& ARRAY['version','parentEmailId','parentThreadId','parentBlobHash','parentSize','parentSubjectHash'])
   OR context-ARRAY['version','parentEmailId','parentThreadId','parentBlobHash','parentSize','parentSubjectHash']!='{}'::jsonb
   OR context->'version' IS DISTINCT FROM '1'::jsonb THEN RAISE EXCEPTION 'reply context shape'; END IF;
  FOREACH field IN ARRAY ARRAY['parentEmailId','parentThreadId'] LOOP
   IF jsonb_typeof(context->field) IS DISTINCT FROM 'string' OR context->>field !~ '^[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}$' THEN RAISE EXCEPTION 'reply context UUID'; END IF;
  END LOOP;
  FOREACH field IN ARRAY ARRAY['parentBlobHash','parentSubjectHash'] LOOP
   IF jsonb_typeof(context->field) IS DISTINCT FROM 'string' OR context->>field !~ '^[a-f0-9]{64}$' THEN RAISE EXCEPTION 'reply context hash'; END IF;
  END LOOP;
  IF jsonb_typeof(context->'parentSize') IS DISTINCT FROM 'number' OR context->>'parentSize' !~ '^[0-9]{1,8}$' THEN RAISE EXCEPTION 'reply context size'; END IF;
  IF (context->>'parentSize')::bigint>16777216 THEN RAISE EXCEPTION 'reply context size limit'; END IF;
 END IF;
 IF NEW.header_cache_fingerprint IS DISTINCT FROM engine_header_cache_fingerprint_v2(NEW.id,NEW.account_id,NEW.blob_hash,NEW.size,NEW.thread_id,
  NEW.header_cache_format,NEW.parsed,NEW.header_operational_facts,NEW.sent_at_sort_seconds,NEW.sent_at_sort_nanos,NEW.reply_parent_context) THEN
  RAISE EXCEPTION 'header fingerprint mismatch';
 END IF;
 RETURN NEW;
END;
$$;

CREATE TRIGGER engine_emails_header_cache_v2
BEFORE INSERT OR UPDATE OF parsed,header_cache_format,header_operational_facts,id,account_id,blob_hash,size,thread_id,
 sent_at_sort_seconds,sent_at_sort_nanos,reply_parent_context,header_cache_fingerprint
ON engine_emails FOR EACH ROW EXECUTE FUNCTION engine_header_cache_guard_v2();
