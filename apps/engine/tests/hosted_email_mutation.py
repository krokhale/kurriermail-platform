"""Noncreate Email/set boundaries on disposable account/journal/source data."""
import base64
import json
import uuid


class EmailMutationCases:
    def em_seed(self, count=3):
        f = self.compose_fixture()
        rows = [self.thread_import(f, uuid.uuid4().hex+'@mutation.invalid', subject='Mutation boundary fixture') for _ in range(count)]
        return f, rows

    def em_call(self, f, fields, created=None, token=None):
        body = {'using':['urn:ietf:params:jmap:core','urn:kurriermail:params:jmap:mail-preview'],
                'methodCalls':[['Email/set',{'accountId':f['sender']['id'],**fields},'mutation']]}
        if created is not None:
            body['createdIds'] = created
        code, value = self.call('POST','/jmap',body,token=token or f['tokens'][0])
        self.assertEqual(code,200)
        return value['methodResponses'][0]

    def em_ok(self, f, fields, **options):
        result = self.em_call(f,fields,**options)
        self.assertEqual(result[0],'Email/set',result)
        return result[1]

    def em_error(self, f, fields, error='invalidArguments', **options):
        result = self.em_call(f,fields,**options)
        self.assertEqual(result[0],'error',result)
        self.assertEqual(result[1],{'type':error})

    def em_snapshot(self, f):
        account = str(uuid.UUID(f['sender']['id']))
        tenant = str(uuid.UUID(f['tenant']['id']))
        return self.sql("SELECT md5(jsonb_build_array((SELECT to_jsonb(a) FROM engine_accounts a WHERE id='"+account+"'),(SELECT jsonb_agg(to_jsonb(e) ORDER BY id) FROM engine_emails e WHERE account_id='"+account+"'),(SELECT jsonb_agg(to_jsonb(m) ORDER BY id) FROM engine_memberships m WHERE account_id='"+account+"'),(SELECT jsonb_agg(to_jsonb(f) ORDER BY id) FROM engine_folders f WHERE account_id='"+account+"'),(SELECT jsonb_agg(to_jsonb(c) ORDER BY state,object_type,object_id) FROM engine_changes c WHERE account_id='"+account+"'),(SELECT jsonb_agg(to_jsonb(a) ORDER BY id) FROM engine_audit a WHERE tenant_id='"+tenant+"'))::text)")

    def em_get(self, f, ids):
        return self.jmap(f['tokens'][0],'Email/get',{'accountId':f['sender']['id'],'ids':ids,'properties':['id','blobId','threadId','keywords','mailboxIds']})[1]

    def test_129_email_mutation_arguments_null_count_aliases_and_write_guard(self):
        f, rows = self.em_seed(1)
        before = self.em_snapshot(f)
        empty = self.em_ok(f,{})
        self.assertEqual(empty['oldState'],empty['newState'])
        for key in ['created','notCreated','updated','notUpdated','destroyed','notDestroyed']:
            self.assertIsNone(empty[key])
        for fields in [{'create':None,'update':None,'destroy':None,'ifInState':None},{'create':{},'update':{},'destroy':[]}]:
            self.assertEqual(self.em_ok(f,fields),empty)
        for fields in [{'unknown':None},{'create':False},{'update':[]},{'destroy':{}},{'destroy':[None]},{'update':{'bad id':{}}},{'destroy':['#bad id']},{'ifInState':False},{'ifInState':'é'*1025}]:
            self.em_error(f,fields)
        self.em_error(f,{'destroy':[rows[0]['id']]*101},'requestTooLarge')
        self.em_error(f,{'destroy':['bad id']+[rows[0]['id']]*100})
        self.em_error(f,{'update':{str(uuid.uuid4()):{} for _ in range(101)}},'requestTooLarge')
        for alias in [f['sender']['id'].replace('-',''),f['sender']['id'].upper()]:
            if alias != f['sender']['id']:
                self.em_error(f,{'accountId':alias},'accountNotFound')
        for alias in [rows[0]['id'].replace('-',''),rows[0]['id'].upper()]:
            if alias != rows[0]['id']:
                self.assertEqual(self.em_ok(f,{'update':{alias:None}})['notUpdated'][alias],{'type':'notFound'})
                result = self.em_ok(f,{'update':{alias:None},'destroy':[alias]})
                self.assertEqual(result['notUpdated'][alias],{'type':'willDestroy'})
                self.assertEqual(result['notDestroyed'][alias],{'type':'notFound'})
        for guard in ['', 'unknown', 'é'*1024]:
            self.em_error(f,{'ifInState':guard},'stateMismatch')
        text = base64.urlsafe_b64decode(empty['oldState']+'='*((-len(empty['oldState']))%4)).decode()
        prefix, count = text.rsplit(':',1)
        alias = base64.urlsafe_b64encode((prefix+':+00'+count).encode()).rstrip(b'=').decode()
        self.assertNotEqual(alias,empty['oldState'])
        self.assertEqual(self.em_ok(f,{'ifInState':alias}),empty)
        self.assertEqual(self.em_snapshot(f),before)

    def test_130_email_mutation_patch_errors_default_reset_and_raw_slash_compatibility(self):
        f, rows = self.em_seed(2)
        target = rows[0]['id']
        raw = self.raw_download(f['tokens'][0],f['sender']['id'],rows[0]['blobId'])
        before = self.em_snapshot(f)
        cases = [(None,'invalidPatch'),(False,'invalidPatch'),([], 'invalidPatch'),
                 ({'keywords':{},'keywords/x':True},'invalidPatch'),
                 ({'mailboxIds':{},'mailboxIds/x':True},'invalidPatch'),
                 ({'keywords/x~2':True},'invalidPatch'),
                 ({'mailboxIds/x~':True},'invalidPatch'),
                 ({'MUTATION_PRIVATE_FIELD':True},'invalidProperties'),
                 ({'keywords':{'x':False}},'invalidProperties'),
                 ({'keywords':{'x'*129:True}},'invalidProperties'),
                 ({'keywords':{str(i):True for i in range(65)}},'invalidProperties'),
                 ({'mailboxIds':None},'invalidProperties'),
                 ({'mailboxIds':{}},'invalidProperties'),
                 ({'mailboxIds':{f['roles']['inbox']:False}},'invalidProperties'),
                 ({'mailboxIds':{str(uuid.uuid4()):True}},'invalidProperties')]
        for patch, error in cases:
            result = self.em_ok(f,{'update':{target:patch}})
            self.assertEqual(result['notUpdated'][target]['type'],error)
            properties = result['notUpdated'][target].get('properties',[])
            self.assertEqual(len(properties),len(set(properties)))
            self.assertTrue(set(properties)<= {'keywords','mailboxIds'})
            self.assertEqual(result['oldState'],result['newState'])
            self.assertEqual(self.em_snapshot(f),before)
        missing = str(uuid.uuid4())
        self.assertEqual(self.em_ok(f,{'update':{missing:None}})['notUpdated'][missing],{'type':'notFound'})
        ambiguous = self.em_ok(f,{'update':{target:{'keywords':{'bad':False},'mailboxIds':{f['roles']['inbox']:True}}}})
        self.assertEqual(ambiguous['notUpdated'][target],{'type':'invalidProperties'})
        self.assertEqual(self.em_snapshot(f),before)
        mixed = self.em_ok(f,{'update':{target:{'keywords/a/b':True},rows[1]['id']:{'mailboxIds':{str(uuid.uuid4()):True}}}})
        self.assertEqual(mixed['updated'],{target:None})
        self.assertEqual(mixed['notUpdated'][rows[1]['id']],{'type':'invalidProperties','properties':['mailboxIds']})
        self.assertEqual(self.em_get(f,[target])['list'][0]['keywords'],{'a/b':True})
        self.em_ok(f,{'update':{target:{'keywords/a~1b':None,'keywords/$seen':True}}})
        reset = self.em_ok(f,{'update':{target:{'keywords':None}}})
        self.assertNotEqual(reset['oldState'],reset['newState'])
        self.assertEqual(self.em_get(f,[target])['list'][0]['keywords'],{})
        before = self.em_snapshot(f)
        # Raw destination UUID value decoding deliberately retains its prior policy.
        noop = self.em_ok(f,{'update':{target:{'mailboxIds':{f['roles']['inbox'].replace('-',''):True},'keywords':None}}})
        self.assertEqual(noop['updated'],{target:None})
        self.assertEqual(noop['oldState'],noop['newState'])
        self.assertEqual(self.em_snapshot(f),before)
        self.assertEqual(self.raw_download(f['tokens'][0],f['sender']['id'],rows[0]['blobId']),raw)

    def test_131_email_mutation_local_references_collisions_duplicates_and_overlap(self):
        f, rows = self.em_seed()
        a,b,c = [row['id'] for row in rows]
        created = {'message':a,'folder':f['roles']['inbox']}
        result = self.em_ok(f,{'update':{'#message':{'mailboxIds':{'#folder':True},'keywords/#folder':True}}},created=created)
        self.assertEqual(result['updated'],{a:None})
        self.assertEqual(self.em_get(f,[a])['list'][0]['keywords'],{'#folder':True})
        before = self.em_snapshot(f)
        self.em_error(f,{'update':{a:{},'#message':{}}},created=created)
        self.assertEqual(self.em_snapshot(f),before)
        for bad, error in [({'mailboxIds':{'#folder':True,f['roles']['inbox']:True}},'invalidProperties'),
                           ({'mailboxIds/#folder':True,'mailboxIds/'+f['roles']['inbox']:True},'invalidPatch')]:
            result = self.em_ok(f,{'update':{a:bad,b:{'keywords/$flagged':True}}},created=created)
            self.assertEqual(result['notUpdated'][a]['type'],error)
            self.assertEqual(result['updated'],{b:None})
        result = self.em_ok(f,{'update':{'#unresolved':None,a:{'mailboxIds':{'#unresolved':True}}}})
        self.assertEqual(result['notUpdated']['#unresolved'],{'type':'notFound'})
        self.assertEqual(result['notUpdated'][a],{'type':'invalidProperties','properties':['mailboxIds']})
        duplicate = self.em_ok(f,{'destroy':[a,'#message',a]},created=created)
        self.assertEqual(duplicate['destroyed'],[a]);self.assertIsNone(duplicate['notDestroyed'])
        overlap = self.em_ok(f,{'update':{c:None,'missing':{}},'destroy':[c,'missing']})
        self.assertEqual(overlap['notUpdated'],{c:{'type':'willDestroy'},'missing':{'type':'willDestroy'}})
        self.assertEqual(overlap['destroyed'],[c])
        self.assertEqual(overlap['notDestroyed'],{'missing':{'type':'notFound'}})
        self.assertEqual(self.em_get(f,[a,b,c])['notFound'],[a,c])

    def test_132_email_mutation_atomic_items_and_fatal_database_rollback(self):
        f, rows = self.em_seed()
        a,b,c = sorted(row['id'] for row in rows)
        before_uids = self.sql("SELECT jsonb_agg(jsonb_build_array(id,next_uid) ORDER BY id)::text FROM engine_folders WHERE account_id='"+f['sender']['id']+"'")
        result = self.em_ok(f,{'update':{a:{'keywords/$flagged':True},b:{'mailboxIds':{str(uuid.uuid4()):True}}}})
        self.assertEqual(result['updated'],{a:None})
        self.assertEqual(result['notUpdated'][b]['type'],'invalidProperties')
        self.assertEqual(self.sql("SELECT jsonb_agg(jsonb_build_array(id,next_uid) ORDER BY id)::text FROM engine_folders WHERE account_id='"+f['sender']['id']+"'"),before_uids)
        for action, fields in [('email.update',{'update':{a:{'mailboxIds':{f['roles']['trash']:True}},c:{'mailboxIds':{f['roles']['trash']:True}}}}),('email.destroy',{'destroy':[a,c]})]:
            self.sql("CREATE FUNCTION engine_test_mutation_fault() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN IF NEW.action='"+action+"' AND NEW.resource_id='"+c+"' THEN RAISE EXCEPTION USING ERRCODE='23514',MESSAGE='synthetic_mutation_fault_marker'; END IF; RETURN NEW; END $$; CREATE TRIGGER engine_test_mutation_fault BEFORE INSERT ON engine_audit FOR EACH ROW EXECUTE FUNCTION engine_test_mutation_fault();")
            try:
                before = self.em_snapshot(f)
                self.em_error(f,fields,'serverFail')
                self.assertEqual(self.em_snapshot(f),before)
            finally:
                self.sql('DROP TRIGGER engine_test_mutation_fault ON engine_audit; DROP FUNCTION engine_test_mutation_fault();')

    def test_133_email_mutation_current_modify_precedes_items_and_preserves_unreadable_source(self):
        f, rows = self.em_seed(1)
        raw = self.raw_download(f['tokens'][0],f['sender']['id'],rows[0]['blobId'])
        # A malformed known CTE is still organizable without MIME decoding.
        malformed = b'From: source@engine.test\r\nSubject: Mutation boundary fixture\r\nContent-Type: text/plain\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\n=GG'
        code, upload = self.call('POST','/jmap/upload/'+f['sender']['id'],raw=malformed,token=f['tokens'][0],extra_headers={'Content-Type':'message/rfc822'})
        self.assertEqual(code,201)
        imported = self.jmap(f['tokens'][0],'Email/import',{'accountId':f['sender']['id'],'emails':{'bad':{'blobId':upload['blobId'],'mailboxIds':{f['roles']['inbox']:True}}}})[1]['created']['bad']
        result = self.em_ok(f,{'update':{imported['id']:{'keywords/$flagged':True}}})
        self.assertEqual(result['updated'],{imported['id']:None})
        self.assertEqual(self.raw_download(f['tokens'][0],f['sender']['id'],imported['blobId']),(200,malformed))
        self.assertEqual(self.jmap(f['tokens'][0],'Email/get',{'accountId':f['sender']['id'],'ids':[imported['id']],'properties':['bodyStructure']})[1],{'type':'invalidData'})
        self.assertEqual(self.raw_download(f['tokens'][0],f['sender']['id'],rows[0]['blobId']),raw)
        peer = f['tokens'][1]
        path = f['prefix']+'/accounts/'+f['sender']['id']+'/grants/'+f['people'][1]['id']
        self.put(path,{'read':True,'modify':False,'sendAsAddressIds':[]})
        before = self.em_snapshot(f)
        for fields in [{},{'ifInState':'unknown'},{'update':{rows[0]['id']:None}},{'destroy':[rows[0]['id']]}]:
            self.em_error(f,fields,'forbidden',token=peer)
        self.em_error(f,{'update':{rows[0]['id']:{},'#same':{}}},created={'same':rows[0]['id']},token=peer,error='forbidden')
        self.assertEqual(self.em_snapshot(f),before)
        self.put(path,{'read':False,'modify':False,'sendAsAddressIds':[]})
        before = self.em_snapshot(f)
        self.em_error(f,{'ifInState':'unknown','destroy':[rows[0]['id']]},'accountNotFound',token=peer)
        self.assertEqual(self.em_snapshot(f),before)
