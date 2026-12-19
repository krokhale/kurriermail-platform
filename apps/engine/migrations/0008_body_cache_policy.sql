CREATE FUNCTION public.engine_omit_body_cache_v1() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF jsonb_typeof(NEW.parsed) = 'object' THEN
        NEW.parsed := NEW.parsed - ARRAY['bodyValues','textBody','htmlBody','attachments']::text[];
    END IF;
    RETURN NEW;
END;
$$;

CREATE TRIGGER engine_emails_omit_body_cache_v1
BEFORE INSERT OR UPDATE OF parsed ON public.engine_emails
FOR EACH ROW EXECUTE FUNCTION public.engine_omit_body_cache_v1();
