"""Conversation/reply behavior on the owning disposable PostgreSQL HTTP fixture."""
import concurrent.futures
import email.parser
import email.policy
import json
import uuid


class ThreadCases:
    def thread_import(self, f, message_id=None, references=(), subject='Conversation', **extra):
        headers = {'From': 'Author <author@engine.test>', 'To': f['address']['email'],
                   'Subject': subject, **extra.pop('headers', {})}
        if message_id is not None:
            headers['Message-ID'] = '<' + message_id + '>'
        if references:
            headers['References'] = ' '.join('<' + i + '>' for i in references)
        raw = ('\r\n'.join(k + ': ' + v for k, v in headers.items()) + '\r\n\r\nSynthetic thread body.\r\n').encode()
        code, upload = self.call('POST', '/jmap/upload/' + f['sender']['id'], raw=raw,
                                 token=f['tokens'][0], extra_headers={'Content-Type': 'message/rfc822'})
        self.assertEqual(code, 201)
        result = self.jmap(f['tokens'][0], 'Email/import', {'accountId': f['sender']['id'],
                           'emails': {'one': {'blobId': upload['blobId'],
                                              'mailboxIds': {f['roles']['inbox']: True}, **extra}}})
        self.assertEqual(result[0], 'Email/import', result)
        return result[1]['created']['one']

    def thread_get(self, f, ids, **fields):
        result = self.jmap(f['tokens'][0], 'Thread/get', {'accountId': f['sender']['id'], 'ids': ids, **fields})
        self.assertEqual(result[0], 'Thread/get', result)
        return result[1]

    def test_43_reverse_arrival_subject_guard_and_independent_duplicate_delivery(self):
        f = self.compose_fixture()
        root_id, child_id = uuid.uuid4().hex+'@x', uuid.uuid4().hex+'@x'
        before = self.thread_get(f, [])['state']
        child = self.thread_import(f, child_id, [root_id], ' Re: Fwd: Conversation ', receivedAt='2027-01-02T00:00:00Z')
        root = self.thread_import(f, root_id, subject='CON VERSATION', receivedAt='2027-01-01T00:00:00Z')
        duplicate = self.thread_import(f, root_id, receivedAt='2027-01-01T00:00:00Z')
        self.assertEqual(child['threadId'], root['threadId'])
        self.assertEqual(root['threadId'], duplicate['threadId'])
        self.assertNotEqual(root['id'], duplicate['id'])
        group = self.thread_get(f, [root['threadId']])['list'][0]
        self.assertEqual(group['emailIds'], sorted([root['id'], duplicate['id']])+[child['id']])
        changed = self.thread_import(f, uuid.uuid4().hex+'@x', [root_id], 'Different subject')
        unrelated = self.thread_import(f, uuid.uuid4().hex+'@x')
        self.assertNotEqual(changed['threadId'], root['threadId'])
        self.assertNotEqual(unrelated['threadId'], root['threadId'])
        changes = self.jmap(f['tokens'][0], 'Thread/changes', {'accountId': f['sender']['id'], 'sinceState': before})[1]
        self.assertEqual(set(changes['created']), {root['threadId'], changed['threadId'], unrelated['threadId']})
        self.assertEqual(changes['updated'], [])
        self.restart_hosted('thread-reverse')
        self.assertEqual(self.thread_get(f, [root['threadId']])['list'][0], group)

    def test_44_late_bridge_stable_ids_collapse_and_thread_tombstones(self):
        f = self.compose_fixture()
        ids = [uuid.uuid4().hex+'@x' for _ in range(3)]
        a = self.thread_import(f, ids[0], receivedAt='2027-01-01T00:00:00Z')
        b = self.thread_import(f, ids[1], receivedAt='2027-01-02T00:00:00Z')
        at = self.thread_get(f, [])['state']
        bridge = self.thread_import(f, ids[2], [ids[0], ids[1]], receivedAt='2027-01-03T00:00:00Z')
        self.assertEqual(bridge['threadId'], a['threadId'])
        self.assertNotEqual(b['threadId'], a['threadId'])
        query = self.jmap(f['tokens'][0], 'Email/query', {'accountId': f['sender']['id'], 'collapseThreads': True,
                          'calculateTotal': True, 'position': 1, 'limit': 1})[1]
        self.assertEqual(query['ids'], [b['id']]); self.assertEqual(query['total'], 2)
        changes = self.jmap(f['tokens'][0], 'Thread/changes', {'accountId': f['sender']['id'], 'sinceState': at})[1]
        self.assertEqual(changes['updated'], [a['threadId']]); self.assertEqual(changes['created'], [])
        # Flag/move operations do not change Thread/emailIds.
        self.jmap(f['tokens'][0], 'Email/set', {'accountId': f['sender']['id'], 'update': {a['id']: {'keywords/$seen': True}}})
        self.assertEqual(self.thread_get(f, [])['state'], changes['newState'])
        self.jmap(f['tokens'][0], 'Email/set', {'accountId': f['sender']['id'], 'destroy': [a['id'], bridge['id']]})
        gone = self.thread_get(f, [a['threadId']]); self.assertEqual(gone['notFound'], [a['threadId']])
        changes = self.jmap(f['tokens'][0], 'Thread/changes', {'accountId': f['sender']['id'], 'sinceState': changes['newState']})[1]
        self.assertEqual(changes['destroyed'], [a['threadId']])
        new = self.thread_import(f, ids[0])
        self.assertNotEqual(new['threadId'], a['threadId'])
        self.assertEqual(self.thread_get(f, [b['threadId']])['list'][0]['emailIds'], [b['id']])

    def test_45_reply_to_reply_all_bcc_privacy_and_rfc_header_chain(self):
        f = self.compose_fixture()
        parent_id = uuid.uuid4().hex+'@x'; ancestor = uuid.uuid4().hex+'@x'
        source = self.thread_import(f, parent_id, [ancestor], headers={
            'Reply-To': 'Reply Person <reply@engine.test>',
            'To': f['address']['email']+', Other <other@engine.test>',
            'Cc': 'OTHER@engine.test, Third <third@engine.test>', 'Bcc': 'hidden@engine.test'})
        args = {'accountId': f['sender']['id'], 'emailId': source['id']}
        single = self.jmap(f['tokens'][0], 'Email/prepareReply', args)[1]
        self.assertEqual([a['email'] for a in single['to']], ['reply@engine.test']); self.assertEqual(single['cc'], [])
        all_reply = self.jmap(f['tokens'][0], 'Email/prepareReply', {**args, 'replyAll': True})[1]
        self.assertEqual([a['email'] for a in all_reply['to']], ['reply@engine.test', 'other@engine.test'])
        self.assertEqual([a['email'] for a in all_reply['cc']], ['third@engine.test'])
        self.assertNotIn('hidden@engine.test', json.dumps(all_reply))
        self.assertEqual(all_reply['inReplyTo'], [parent_id]); self.assertEqual(all_reply['references'], [ancestor, parent_id])
        draft_args = self.draft_args(f, **{k: all_reply[k] for k in ['subject', 'inReplyTo', 'references']})
        draft, _ = self.save_draft(f, draft_args)
        self.assertEqual(draft['threadId'], source['threadId'])
        code, raw = self.raw_download(f['tokens'][0], f['sender']['id'], draft['blobId']); self.assertEqual(code, 200)
        mime = email.parser.BytesParser(policy=email.policy.default).parsebytes(raw)
        self.assertEqual(str(mime['In-Reply-To']), '<'+parent_id+'>')
        self.assertEqual(str(mime['References']), '<'+ancestor+'> <'+parent_id+'>')
        self.assertNotEqual(str(mime['Message-ID']), '<'+parent_id+'>')
        self.assertEqual(self.jmap(f['tokens'][0], 'Email/set', draft_args)[1]['created']['draft'], draft)

    def test_46_replacement_preserves_message_id_and_subject_changes_fork(self):
        f = self.compose_fixture()
        first, _ = self.save_draft(f)
        initial = self.jmap(f['tokens'][0], 'Email/get', {'accountId': f['sender']['id'], 'ids': [first['id']]})[1]['list'][0]
        args = self.draft_args(f, subject='Re: Synthetic compose')
        args.update(kurrierReplaceDraftId=first['id'], ifInState=self.jmap(f['tokens'][0], 'Email/get', {'accountId': f['sender']['id'], 'ids': []})[1]['state'])
        replacement, _ = self.save_draft(f, args)
        self.assertEqual(replacement['threadId'], first['threadId'])
        self.assertEqual(self.jmap(f['tokens'][0], 'Email/get', {'accountId': f['sender']['id'], 'ids': [replacement['id']]})[1]['list'][0]['messageId'], initial['messageId'])
        changed = self.draft_args(f, subject='An unrelated conversation')
        changed.update(kurrierReplaceDraftId=replacement['id'], ifInState=self.jmap(f['tokens'][0], 'Email/get', {'accountId': f['sender']['id'], 'ids': []})[1]['state'])
        new, _ = self.save_draft(f, changed)
        self.assertNotEqual(new['threadId'], first['threadId'])
        self.assertEqual(self.thread_get(f, [first['threadId']])['notFound'], [first['threadId']])
        self.assertEqual(self.jmap(f['tokens'][0], 'Email/set', changed)[1]['created']['draft'], new)

    def test_47_thread_scope_revocation_invalid_ids_and_readonly_preparation(self):
        f = self.compose_fixture(); mid=uuid.uuid4().hex+'@x'
        a = self.thread_import(f, mid)
        other = self.compose_fixture(); b = self.thread_import(other, mid)
        self.assertNotEqual(a['threadId'], b['threadId'])
        self.assertEqual(self.thread_get(f, [b['threadId']])['notFound'], [b['threadId']])
        self.assertEqual(self.jmap(f['tokens'][0], 'Thread/get', {'accountId': f['sender']['id'], 'ids': [], 'properties': ['bad']})[1]['type'], 'invalidArguments')
        malformed = self.draft_args(f, inReplyTo=['x@y\r\nBcc: bad@x'])
        self.assertEqual(self.jmap(f['tokens'][0], 'Email/set', malformed)[1]['type'], 'invalidArguments')
        self.put(f['prefix']+'/accounts/'+f['sender']['id']+'/grants/'+f['people'][0]['id'], {'read': True, 'modify': False, 'sendAsAddressIds': []})
        self.assertEqual(self.jmap(f['tokens'][0], 'Email/prepareReply', {'accountId': f['sender']['id'], 'emailId': a['id']})[0], 'Email/prepareReply')
        self.assertEqual(self.jmap(f['tokens'][0], 'Email/set', self.draft_args(f))[1]['type'], 'forbidden')
        self.put(f['prefix']+'/accounts/'+f['sender']['id']+'/grants/'+f['people'][0]['id'], {'read': False, 'modify': False, 'sendAsAddressIds': []})
        for method,args in [('Thread/get', {'ids': [a['threadId']]}), ('Email/prepareReply', {'emailId': a['id']})]:
            self.assertEqual(self.jmap(f['tokens'][0], method, {'accountId': f['sender']['id'], **args})[1]['type'], 'accountNotFound')

    def test_48_concurrent_siblings_case_sensitive_ids_and_missing_id(self):
        f = self.compose_fixture(); ancestor=uuid.uuid4().hex+'@x'
        with concurrent.futures.ThreadPoolExecutor(max_workers=4) as pool:
            results = list(pool.map(lambda _: self.thread_import(f, uuid.uuid4().hex+'@x', [ancestor]), range(4)))
        self.assertEqual(len({r['threadId'] for r in results}), 1)
        upper=self.thread_import(f, 'UPPER@x'); lower=self.thread_import(f, 'upper@x')
        self.assertNotEqual(upper['threadId'], lower['threadId'])
        missing=self.thread_import(f)
        prepared=self.jmap(f['tokens'][0], 'Email/prepareReply', {'accountId': f['sender']['id'], 'emailId': missing['id']})[1]
        self.assertEqual(prepared['inReplyTo'], []); self.assertEqual(prepared['references'], [])

    def test_49_internal_delivery_uses_recipient_thread_and_no_duplicate_ids(self):
        f = self.compose_fixture()
        parent_id = uuid.uuid4().hex+'@x'
        incoming = self.thread_import(f, parent_id)
        reply, _ = self.save_draft(f, self.draft_args(f, subject='Re: Conversation', inReplyTo=[parent_id], references=[parent_id]))
        self.assertEqual(reply['threadId'], incoming['threadId'])
        job, _ = self.submit(f, reply); self.job_status(f, job, 'delivered')
        recipient = self.target_messages(f)[0]
        item = self.jmap(f['tokens'][1], 'Email/get', {'accountId': f['targets'][0]['id'], 'ids': [recipient]})[1]['list'][0]
        self.assertNotEqual(item['threadId'], reply['threadId'])
        self.assertEqual(item['inReplyTo'], [parent_id]); self.assertEqual(item['references'], [parent_id])

    def test_50_thread_sse_reconciliation_and_connected_revocation(self):
        f = self.compose_fixture()
        connection, response = self.open_events(f['tokens'][0], 'types=Thread&closeafter=no&ping=1')
        try:
            kind, initial = self.read_event(response); self.assertEqual(kind, 'state')
            cursor = initial['changed'][f['sender']['id']]['Thread']
            self.assertEqual(set(initial['changed'][f['sender']['id']]), {'Thread'})
            created = self.thread_import(f, uuid.uuid4().hex+'@x')
            for _ in range(5):
                kind, value = self.read_event(response)
                if kind == 'state': break
            self.assertEqual(kind, 'state')
            changes = self.jmap(f['tokens'][0], 'Thread/changes', {'accountId': f['sender']['id'], 'sinceState': cursor})[1]
            self.assertEqual(changes['created'], [created['threadId']])
            self.assertEqual(value['changed'][f['sender']['id']]['Thread'], changes['newState'])
            self.put(f['prefix']+'/accounts/'+f['sender']['id']+'/grants/'+f['people'][0]['id'], {'read': False, 'modify': False, 'sendAsAddressIds': []})
            for _ in range(5):
                kind, _ = self.read_event(response)
                if kind is None: break
            self.assertIsNone(kind)
        finally:
            connection.close()

    def test_51_uid_failure_rolls_back_thread_reservations_and_replay_receipt(self):
        f = self.compose_fixture(); folder=f['roles']['drafts']
        before=self.thread_get(f, [])['state']
        self.sql("UPDATE engine_folders SET next_uid=4294967295 WHERE id='"+folder+"'")
        args=self.draft_args(f, inReplyTo=['reservation@x'], references=['reservation@x'])
        self.assertEqual(self.jmap(f['tokens'][0], 'Email/set', args)[1]['type'], 'serverFail')
        self.assertEqual(self.sql("SELECT count(*) FROM engine_thread_keys WHERE account_id='"+f['sender']['id']+"'"), '0')
        self.assertEqual(self.sql("SELECT count(*) FROM engine_mail_mutations WHERE account_id='"+f['sender']['id']+"'"), '0')
        self.assertEqual(self.thread_get(f, [])['state'], before)
        self.sql("UPDATE engine_folders SET next_uid=1 WHERE id='"+folder+"'")
        draft, _=self.save_draft(f, args)
        self.assertEqual(self.thread_get(f, [draft['threadId']])['list'][0]['emailIds'], [draft['id']])

    def batch(self, token, calls, **fields):
        code,value=self.call('POST','/jmap',{'using':['urn:ietf:params:jmap:core','urn:kurriermail:params:jmap:mail-preview'], 'methodCalls':calls, **fields},token=token)
        self.assertEqual(code,200)
        return value['methodResponses']

    def test_52_result_reference_query_email_thread_pipeline(self):
        f=self.compose_fixture(); root=uuid.uuid4().hex+'@x'
        first=self.thread_import(f, root); second=self.thread_import(f,uuid.uuid4().hex+'@x',[root])
        ref=lambda name,call,path:{'resultOf':call,'name':name,'path':path}
        response=self.batch(f['tokens'][0],[
            ['Email/query',{'accountId':f['sender']['id'],'collapseThreads':True},'q'],
            ['Email/get',{'accountId':f['sender']['id'],'#ids':ref('Email/query','q','/ids'),'properties':['threadId']},'e'],
            ['Thread/get',{'accountId':f['sender']['id'],'#ids':ref('Email/get','e','/list/*/threadId')},'t'],
            ['Email/get',{'accountId':f['sender']['id'],'#ids':ref('Thread/get','t','/list/*/emailIds'),'properties':['subject']},'all']])
        self.assertEqual([r[0] for r in response],['Email/query','Email/get','Thread/get','Email/get'])
        self.assertEqual({r['id'] for r in response[3][1]['list']},{first['id'],second['id']})

    def test_53_result_reference_errors_do_not_mutate_or_poison_later_calls(self):
        f=self.compose_fixture()
        ref=lambda call,name='Core/echo',path='/value':{'resultOf':call,'name':name,'path':path}
        response=self.batch(f['tokens'][0],[
            ['Core/echo',{'value':[1,2],'nested':{'#literal':'unchanged'}},'a'],
            ['Core/echo',{'#v':ref('a')},'good'],
            ['Core/echo',{'v':1,'#v':ref('a')},'collision'],
            ['Core/echo',{'#v':ref('future')},'forward'],
            ['Core/echo',{'#v':ref('a','Other/get')},'name'],
            ['Core/echo',{'#v':ref('a',path='/missing')},'missing'],
            ['Core/echo',{'#v':ref('a',path='/value/01')},'index'],
            ['Core/echo',{'ok':True},'last']])
        self.assertEqual(response[0][1]['nested'],{'#literal':'unchanged'})
        self.assertEqual(response[1][1],{'v':[1,2]})
        self.assertEqual(response[2][1]['type'],'invalidArguments')
        self.assertTrue(all(r[1]['type']=='invalidResultReference' for r in response[3:7]))
        self.assertEqual(response[7][1],{'ok':True})

    def test_54_implicit_submission_response_cannot_shadow_first_result(self):
        f=self.compose_fixture(); draft,_=self.save_draft(f)
        ref=lambda name:{'resultOf':'send','name':name,'path':'/newState'}
        response=self.batch(f['tokens'][0],[
            ['EmailSubmission/set',self.send_args(f,draft),'send'],
            ['Core/echo',{'#state':ref('Email/set')},'implicit'],
            ['Core/echo',{'#state':ref('EmailSubmission/set')},'first']])
        self.assertEqual([r[0] for r in response],['EmailSubmission/set','Email/set','error','Core/echo'])
        self.assertEqual(response[2][1]['type'],'invalidResultReference')
        self.assertEqual(response[3][1]['state'],response[0][1]['newState'])
