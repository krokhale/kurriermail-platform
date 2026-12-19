"""Existing Email query grammar, strict boundaries and honest resync/windows."""
import json
import uuid

MAX = 9007199254740991

class EmailQueryCases:
    def eq_seed(self, count=3):
        f = self.compose_fixture()
        rows = [self.thread_import(f, uuid.uuid4().hex+'@query.invalid', subject='Query boundary fixture', receivedAt=f'2027-01-{i+1:02}T00:00:00Z') for i in range(count)]
        return f, rows

    def eq_call(self, f, fields, method='Email/query'):
        return self.jmap(f['tokens'][0], method, {'accountId':f['sender']['id'], **fields})

    def eq_error(self, f, fields, expected='invalidArguments', method='Email/query'):
        result = self.eq_call(f, fields, method)
        self.assertEqual(result[0], 'error', result)
        self.assertEqual(result[1], {'type':expected})

    def eq_snapshot(self, f):
        account = str(uuid.UUID(f['sender']['id']))
        return self.sql("SELECT md5(jsonb_build_array((SELECT jsonb_agg(to_jsonb(e) ORDER BY id) FROM engine_emails e WHERE account_id='"+account+"'),(SELECT jsonb_agg(to_jsonb(m) ORDER BY id) FROM engine_memberships m WHERE account_id='"+account+"'),(SELECT jsonb_agg(to_jsonb(c) ORDER BY state,object_type,object_id) FROM engine_changes c WHERE account_id='"+account+"'))::text)")

    def eq_number(self, f, key, literal, method='Email/query'):
        args = {'accountId':f['sender']['id']}
        if method == 'Email/queryChanges':
            args['sinceQueryState'] = 'unknown'
        if key.startswith('filter.'):
            args['filter'] = {key.split('.')[1]:'NUMBER_MARKER'}
        else:
            args[key] = 'NUMBER_MARKER'
        body = json.dumps({'using':['urn:ietf:params:jmap:core','urn:kurriermail:params:jmap:mail-preview'],'methodCalls':[[method,args,'number']]}).replace('"NUMBER_MARKER"', literal).encode()
        status, response = self.call('POST','/jmap',raw=body,token=f['tokens'][0])
        self.assertEqual(status,200)
        return response['methodResponses'][0]

    def test_124_email_query_defaults_shapes_aliases_and_unchanged_reads(self):
        f, rows = self.eq_seed()
        before = self.eq_snapshot(f)
        raw = self.raw_download(f['tokens'][0],f['sender']['id'],rows[0]['blobId'])
        base = self.eq_call(f,{})[1]
        self.assertEqual(base['ids'],[row['id'] for row in reversed(rows)])
        self.assertEqual(base['limit'],1000)
        self.assertNotIn('total',base)
        self.assertFalse(base['canCalculateChanges'])
        for fields in [{'limit':None},{'filter':None,'sort':None},{'anchor':None}]:
            self.assertEqual(self.eq_call(f,fields)[1],base)
        self.assertEqual(self.eq_call(f,{'limit':50})[1]['limit'],50)
        self.assertEqual(self.eq_call(f,{'sort':[]})[1]['ids'],sorted(base['ids']))
        self.assertEqual(self.eq_call(f,{'calculateTotal':True})[1]['total'],3)
        self.assertEqual(self.eq_call(f,{'filter':{'inMailbox':f['roles']['inbox'].replace('-','')}})[1],base)
        for fields in [{'position':None},{'anchorOffset':None},{'calculateTotal':None},{'collapseThreads':None},{'filter':False},{'sort':False},{'anchor':'#x'},{'sort':[{'property':'size','isAscending':None}]},{'sort':[{'property':'size','collation':False}]},{'sort':[{'property':'size','extra':None}]},{'limit':False},{'filter':{'hasAttachment':None}}]:
            self.eq_error(f,fields)
        for key in ['sortAsTree','filterAsTree','sinceQueryState','maxChanges','upToId','unknown']:
            self.eq_error(f,{key:None})
            self.eq_error(f,{key:False})
        self.eq_error(f,{'filter':{'text':'unsupported'}},'unsupportedFilter')
        self.eq_error(f,{'sort':[{'property':'subject'}]},'unsupportedSort')
        for alias in [f['sender']['id'].replace('-',''),f['sender']['id'].upper()]:
            if alias != f['sender']['id']:
                self.eq_error(f,{'accountId':alias},'accountNotFound')
        for anchor in [rows[0]['id'].replace('-',''),rows[0]['id'].upper(),'unknown-anchor']:
            if anchor != rows[0]['id']:
                self.eq_error(f,{'anchor':anchor},'anchorNotFound')
        preview = self.call('GET','/.well-known/jmap',token=f['tokens'][0])[1]['capabilities']['urn:kurriermail:params:jmap:mail-preview']
        self.assertEqual(preview['maxEmailQueryCandidates'],10000)
        self.assertEqual(preview['maxEmailQueryLimit'],1000)
        self.assertTrue(all(isinstance(v,bool) for v in preview['features'].values()))
        self.assertEqual(self.eq_snapshot(f),before)
        self.assertEqual(self.raw_download(f['tokens'][0],f['sender']['id'],rows[0]['blobId']),raw)

    def test_125_email_query_represented_numbers_and_safe_windows(self):
        f, _ = self.eq_seed()
        before = self.eq_snapshot(f)
        for key in ['limit','position','anchorOffset','filter.minSize','filter.maxSize','maxChanges']:
            method = 'Email/queryChanges' if key == 'maxChanges' else 'Email/query'
            first = None
            for literal in ['1','1.0','1e0']:
                result = self.eq_number(f,key,literal,method)
                self.assertEqual(result[0],'error' if key == 'maxChanges' else 'Email/query',result)
                if first is None:
                    first = result[1]
                self.assertEqual(result[1],first)
            zero = self.eq_number(f,key,'-0.0',method)
            self.assertEqual(zero[0],'error' if key == 'maxChanges' else 'Email/query',zero)
            if key == 'maxChanges':
                self.assertEqual(zero[1],{'type':'cannotCalculateChanges'})
            for literal in ['1.5','9007199254740992','-9007199254740992','true','"1"']:
                self.assertEqual(self.eq_number(f,key,literal,method)[1],{'type':'invalidArguments'})
            if key not in ['position','anchorOffset']:
                self.assertEqual(self.eq_number(f,key,'-1',method)[1],{'type':'invalidArguments'})
            if key not in ['limit','maxChanges']:
                self.assertEqual(self.eq_number(f,key,'null',method)[1],{'type':'invalidArguments'})
            self.assertEqual(self.eq_number(f,key,str(MAX),method)[0],'error' if key == 'maxChanges' else 'Email/query')
        large = self.eq_call(f,{'position':MAX,'calculateTotal':True})[1]
        self.assertEqual(large['position'],MAX);self.assertEqual(large['ids'],[]);self.assertEqual(large['total'],3)
        negative = self.eq_call(f,{'position':-MAX})[1]
        self.assertEqual(negative['position'],0);self.assertEqual(len(negative['ids']),3)
        ordered = self.eq_call(f,{'sort':[]})[1]['ids']
        first = self.eq_call(f,{'sort':[],'anchor':ordered[0],'anchorOffset':MAX,'position':-1})[1]
        self.assertEqual(first['position'],MAX);self.assertEqual(first['ids'],[])
        self.eq_error(f,{'sort':[],'anchor':ordered[-1],'anchorOffset':MAX})
        self.assertEqual(self.eq_call(f,{'limit':0})[1]['ids'],[])
        self.assertEqual(self.eq_snapshot(f),before)

    def test_126_email_query_changes_validates_before_explicit_resync(self):
        f, _ = self.eq_seed(1)
        before = self.eq_snapshot(f)
        current = self.eq_call(f,{})[1]['queryState']
        for fields in [{'sinceQueryState':''},{'sinceQueryState':current},{'sinceQueryState':'é'*1024,'filter':None,'sort':None,'maxChanges':None,'upToId':None},{'sinceQueryState':'QUERY_PRIVATE_CURSOR_MARKER','maxChanges':0,'collapseThreads':True,'calculateTotal':True,'upToId':'unknown-id','filter':{'minSize':1.0},'sort':[{'property':'size','collation':None}]}]:
            self.eq_error(f,fields,'cannotCalculateChanges','Email/queryChanges')
        for fields in [{},{'sinceQueryState':None},{'sinceQueryState':False},{'sinceQueryState':'é'*1025},{'sinceQueryState':'x','maxChanges':False},{'sinceQueryState':'x','maxChanges':-1},{'sinceQueryState':'x','upToId':'#x'},{'sinceQueryState':'x','upToId':'a'*256},{'sinceQueryState':'x','collapseThreads':None},{'sinceQueryState':'x','calculateTotal':None},{'sinceQueryState':'x','filter':False}]:
            self.eq_error(f,fields,method='Email/queryChanges')
        for key in ['position','anchor','anchorOffset','limit','sortAsTree','filterAsTree','unknown']:
            self.eq_error(f,{'sinceQueryState':'x',key:None},method='Email/queryChanges')
        self.eq_error(f,{'sinceQueryState':'x','filter':{'body':'unsupported'}},'unsupportedFilter','Email/queryChanges')
        self.eq_error(f,{'sinceQueryState':'x','sort':[{'property':'subject'}]},'unsupportedSort','Email/queryChanges')
        self.assertEqual(self.eq_snapshot(f),before)

    def test_127_email_query_interleaved_get_missing_and_current_read(self):
        f, _ = self.eq_seed()
        account, token = f['sender']['id'], f['tokens'][0]
        selected = self.eq_call(f,{'limit':2})[1]['ids']
        victim = selected[0]
        reference = {'resultOf':'query','name':'Email/query','path':'/ids'}
        calls = [['Email/query',{'accountId':account,'limit':2},'query'],['Email/set',{'accountId':account,'destroy':[victim]},'delete'],['Email/get',{'accountId':account,'#ids':reference,'properties':['id','threadId']},'get']]
        status, body = self.call('POST','/jmap',{'using':['urn:ietf:params:jmap:core','urn:kurriermail:params:jmap:mail-preview'],'methodCalls':calls},token=token)
        self.assertEqual(status,200)
        responses = body['methodResponses']
        self.assertEqual([r[0] for r in responses],['Email/query','Email/set','Email/get'])
        self.assertEqual(responses[0][1]['ids'],selected)
        self.assertEqual(responses[1][1]['destroyed'],[victim])
        self.assertEqual(responses[2][1]['notFound'],[victim])
        self.assertEqual([e['id'] for e in responses[2][1]['list']],selected[1:])
        path = f['prefix']+'/accounts/'+account+'/grants/'+f['people'][0]['id']
        self.put(path,{'read':True,'modify':False,'sendAsAddressIds':[]})
        before = self.eq_snapshot(f)
        self.assertEqual(self.eq_call(f,{})[0],'Email/query')
        self.eq_error(f,{'sinceQueryState':'unknown'},'cannotCalculateChanges','Email/queryChanges')
        self.assertEqual(self.eq_snapshot(f),before)
        self.put(path,{'read':False,'modify':False,'sendAsAddressIds':[]})
        before = self.eq_snapshot(f)
        for anchor in [selected[-1],'unknown-anchor']:
            self.eq_error(f,{'anchor':anchor},'accountNotFound')
        for since in [responses[0][1]['queryState'],'unknown','']:
            self.eq_error(f,{'sinceQueryState':since},'accountNotFound','Email/queryChanges')
        self.assertEqual(self.eq_snapshot(f),before)

    def eq_bulk(self, f, source, count):
        # Capacity-only setup in this disposable scope: clone a valid canonical
        # source association/fingerprint, memberships/UID frontier and journal.
        account, folder = str(uuid.UUID(f['sender']['id'])), str(uuid.UUID(f['roles']['inbox']))
        source = str(uuid.UUID(source))
        self.sql("""WITH t AS (SELECT * FROM engine_emails WHERE id='"""+source+"""' AND account_id='"""+account+"""'),
          seeds AS (SELECT gen_random_uuid() id FROM generate_series(1,"""+str(count)+""")),
          old_uid AS (SELECT coalesce(max(uid),0) n FROM engine_memberships WHERE folder_id='"""+folder+"""'),
          state AS (SELECT change_state+1 n FROM engine_accounts WHERE id='"""+account+"""'),
          account_state AS (UPDATE engine_accounts SET change_state=(SELECT n FROM state) WHERE id='"""+account+"""' RETURNING id),
          made AS (INSERT INTO engine_emails(id,account_id,blob_hash,size,received_at,thread_id,keywords,parsed,header_cache_format,header_operational_facts,sent_at_sort_seconds,sent_at_sort_nanos,reply_parent_context,header_cache_fingerprint)
            SELECT s.id,t.account_id,t.blob_hash,t.size,t.received_at,t.thread_id,t.keywords,t.parsed,t.header_cache_format,t.header_operational_facts,t.sent_at_sort_seconds,t.sent_at_sort_nanos,NULL,
              engine_header_cache_fingerprint_v2(s.id,t.account_id,t.blob_hash,t.size,t.thread_id,t.header_cache_format,t.parsed,t.header_operational_facts,t.sent_at_sort_seconds,t.sent_at_sort_nanos,NULL)
            FROM seeds s CROSS JOIN t RETURNING id,account_id,thread_id),
          members AS (INSERT INTO engine_memberships(id,account_id,folder_id,email_id,uid)
            SELECT gen_random_uuid(),m.account_id,'"""+folder+"""',m.id,u.n+row_number() OVER(ORDER BY m.id) FROM made m CROSS JOIN old_uid u RETURNING email_id),
          email_changes AS (INSERT INTO engine_changes(account_id,state,object_type,object_id,change_kind)
            SELECT m.account_id,s.n,'Email',m.id,'created' FROM made m CROSS JOIN state s),
          thread_change AS (INSERT INTO engine_changes(account_id,state,object_type,object_id,change_kind)
            SELECT DISTINCT m.account_id,s.n,'Thread',m.thread_id,'updated' FROM made m CROSS JOIN state s),
          folder_change AS (INSERT INTO engine_changes(account_id,state,object_type,object_id,change_kind)
            SELECT '"""+account+"""',s.n,'Mailbox','"""+folder+"""','updated' FROM state s)
          UPDATE engine_folders SET next_uid=(SELECT n FROM old_uid)+(SELECT count(*) FROM seeds)+1 WHERE id='"""+folder+"""';""")

    def test_128_email_query_candidate_capacity_precedes_collapse_not_resync(self):
        f, rows = self.eq_seed(1)
        self.eq_bulk(f,rows[0]['id'],9999)
        result = self.eq_call(f,{'calculateTotal':True})[1]
        self.assertEqual(result['total'],10000);self.assertEqual(len(result['ids']),1000);self.assertEqual(len(set(result['ids'])),1000)
        collapsed = self.eq_call(f,{'calculateTotal':True,'collapseThreads':True})[1]
        self.assertEqual(collapsed['total'],1);self.assertEqual(len(collapsed['ids']),1)
        self.assertEqual(len(self.eq_call(f,{'limit':50})[1]['ids']),50)
        self.eq_bulk(f,rows[0]['id'],1)
        before = self.eq_snapshot(f)
        for fields in [{},{'collapseThreads':True},{'limit':0}]:
            self.eq_error(f,fields,'tooManyObjects')
        self.eq_error(f,{'sinceQueryState':result['queryState'],'collapseThreads':True},'cannotCalculateChanges','Email/queryChanges')
        empty = self.eq_call(f,{'filter':{'hasKeyword':'does-not-exist'},'calculateTotal':True})[1]
        self.assertEqual(empty['ids'],[]);self.assertEqual(empty['total'],0)
        self.assertEqual(self.eq_snapshot(f),before)
