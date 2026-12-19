"""Existing Get contracts in the disposable hosted fixture; no external sends."""
import uuid
import json


class GetCases:
    def get_error(self, token, method, args, expected):
        result = self.jmap(token, method, args)
        self.assertEqual(result[0], 'error', result)
        self.assertEqual(result[1]['type'], expected, result)

    def test_102_get_exact_partitions_types_counts_and_no_uuid_aliases(self):
        f = self.compose_fixture()
        message = self.cache_import(f, b'Subject: Read binding\r\n\r\nReadable body')
        draft, _ = self.save_draft(f)
        job, _ = self.submit(f, draft)  # Existing isolated internal transport only.
        account, token = f['sender']['id'], f['tokens'][0]
        known = {'Mailbox': f['roles']['inbox'], 'Email': message['id'],
                 'Thread': message['threadId'], 'Identity': f['address']['id'],
                 'EmailSubmission': job}
        for kind, identity in known.items():
            method = kind + '/get'
            alias = identity.replace('-', '')
            args = {'accountId': account, 'ids': [identity, 'missing_record', identity, alias, 'missing_record'], 'properties': []}
            result = self.jmap(token, method, args)
            self.assertEqual(result[0], method, result)
            self.assertEqual(result[1]['list'], [{'id': identity}])
            self.assertEqual(result[1]['notFound'], ['missing_record', alias])
            upper = identity.upper()
            if upper != identity:
                self.assertEqual(self.jmap(token, method, {**args, 'ids': [upper]})[1]['notFound'], [upper])
            for malformed in [False, {}, [None], ['bad id'], ['#unresolved']]:
                self.get_error(token, method, {**args, 'ids': malformed}, 'invalidArguments')
            self.get_error(token, method, {**args, 'ids': [identity] * 101}, 'requestTooLarge')
            self.get_error(token, method, {**args, 'ids': [identity] * 100 + ['bad id']}, 'invalidArguments')
            self.get_error(token, method, {**args, 'extra': False}, 'invalidArguments')
            for properties in [False, [None], ['ID'], ['id'] * 101]:
                self.get_error(token, method, {**args, 'properties': properties}, 'invalidArguments')
            self.assertEqual(self.jmap(token, method, {**args, 'ids': [identity], 'properties': ['id'] * 100})[1]['list'], [{'id': identity}])
            self.get_error(token, method, {**args, 'accountId': 'unknown_account'}, 'accountNotFound')
            self.get_error(token, method, {**args, 'accountId': account.replace('-', '')}, 'accountNotFound')
            if kind != 'Email':
                for field in ['bodyProperties', 'fetchTextBodyValues', 'fetchHTMLBodyValues', 'fetchAllBodyValues', 'maxBodyValueBytes']:
                    self.get_error(token, method, {**args, field: None}, 'invalidArguments')
                    self.get_error(token, method, {**args, field: False}, 'invalidArguments')
            for ids in [None, 'omitted']:
                all_args = {'accountId': account, 'properties': ['id']}
                if ids is None:
                    all_args['ids'] = None
                all_result = self.jmap(token, method, all_args)
                self.assertEqual(all_result[0], method, all_result)
                self.assertIn({'id': identity}, all_result[1]['list'])
                self.assertEqual(all_result[1]['notFound'], [])

    def test_103_email_defaults_empty_parts_full_unsigned_int_and_strict_optional_values(self):
        f = self.compose_fixture()
        message = self.cache_import(f, 'Subject: Default projection\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nReadable café'.encode())
        token, account = f['tokens'][0], f['sender']['id']
        args = {'accountId': account, 'ids': [message['id']]}
        expected = set('id blobId threadId mailboxIds keywords size receivedAt messageId inReplyTo references sender from to cc bcc replyTo subject sentAt hasAttachment preview bodyValues textBody htmlBody attachments'.split())
        default = self.jmap(token, 'Email/get', args)[1]['list'][0]
        self.assertEqual(set(default), expected)
        self.assertEqual(default, self.jmap(token, 'Email/get', {**args, 'properties': None})[1]['list'][0])
        self.assertEqual(set(default['textBody'][0]), set('partId blobId size name type charset disposition cid language location'.split()))
        self.assertEqual(self.jmap(token, 'Email/get', {**args, 'bodyProperties': []})[1]['list'][0]['textBody'], [{}])
        large = self.jmap(token, 'Email/get', {**args, 'fetchTextBodyValues': True, 'maxBodyValueBytes': 9007199254740991})[1]['list'][0]
        self.assertEqual(large['bodyValues']['1']['value'], 'Readable café')
        for key in ['bodyProperties', 'fetchTextBodyValues', 'fetchHTMLBodyValues', 'fetchAllBodyValues', 'maxBodyValueBytes']:
            self.get_error(token, 'Email/get', {**args, key: None}, 'invalidArguments')
        for value in [-1, 1.5, 9007199254740992, True]:
            self.get_error(token, 'Email/get', {**args, 'maxBodyValueBytes': value}, 'invalidArguments')

    def test_104_email_and_thread_all_boundaries_and_explicit_reads_past_limit(self):
        f = self.compose_fixture()
        token, account = f['tokens'][0], f['sender']['id']
        code, upload = self.call('POST', '/jmap/upload/' + account, raw=b'Subject: Separate logical records\r\n\r\nBody', token=token, extra_headers={'Content-Type': 'message/rfc822'})
        self.assertEqual(code, 201)
        item = {'blobId': upload['blobId'], 'mailboxIds': {f['roles']['inbox']: True}}
        created = self.jmap(token, 'Email/import', {'accountId': account, 'emails': {'i' + str(n): item for n in range(100)}})
        self.assertEqual(created[0], 'Email/import', created)
        self.assertEqual(len(created[1]['created']), 100)
        first = created[1]['created']['i0']
        for kind in ['Email', 'Thread']:
            result = self.jmap(token, kind + '/get', {'accountId': account, 'properties': []})
            self.assertEqual(result[0], kind + '/get', result)
            self.assertEqual(len(result[1]['list']), 100)
            self.assertEqual(result[1]['notFound'], [])
        self.assertEqual(self.jmap(token, 'Email/import', {'accountId': account, 'emails': {'last': item}})[0], 'Email/import')
        for kind, identity in [('Email', first['id']), ('Thread', first['threadId'])]:
            self.get_error(token, kind + '/get', {'accountId': account, 'ids': None, 'properties': []}, 'requestTooLarge')
            result = self.jmap(token, kind + '/get', {'accountId': account, 'ids': [identity], 'properties': []})
            self.assertEqual(result[1]['list'], [{'id': identity}])
            self.assertEqual(self.jmap(token, kind + '/get', {'accountId': account, 'ids': []})[1]['list'], [])

    def test_105_mailbox_all_bounds_and_retained_identity_total_cap(self):
        f = self.compose_fixture()
        token, account = f['tokens'][0], f['sender']['id']
        count = len(self.jmap(token, 'Mailbox/get', {'accountId': account})[1]['list'])
        result = self.jmap(token, 'Mailbox/set', {'accountId': account, 'create': {'f' + str(n): {'name': 'Read limit ' + str(n)} for n in range(100 - count)}})
        self.assertEqual(result[0], 'Mailbox/set', result)
        self.assertEqual(len(self.jmap(token, 'Mailbox/get', {'accountId': account})[1]['list']), 100)
        self.assertEqual(self.jmap(token, 'Mailbox/set', {'accountId': account, 'create': {'last': {'name': 'Last'}}})[0], 'Mailbox/set')
        self.get_error(token, 'Mailbox/get', {'accountId': account}, 'requestTooLarge')
        self.assertEqual(self.jmap(token, 'Mailbox/get', {'accountId': account, 'ids': []})[1]['list'], [])
        # Disposable SQL-only boundary: management intentionally caps grants at100.
        # Seed99 then1 extra authorized addresses for the100/101 boundary.
        tenant, person = f['tenant']['id'], f['people'][0]['id']
        for start, end in [(1, 99), (100, 100)]:
            self.sql("WITH added AS (INSERT INTO engine_addresses(id,tenant_id,account_id,external_key,email,active) SELECT gen_random_uuid(),'" + tenant + "','" + account + "','get-limit-'||g,gen_random_uuid()::text||'@engine.test',true FROM generate_series(" + str(start) + "," + str(end) + ") g RETURNING id) INSERT INTO engine_send_as(tenant_id,account_id,address_id,principal_id) SELECT '" + tenant + "','" + account + "',id,'" + person + "' FROM added;")
            if end == 99:
                self.assertEqual(len(self.jmap(token, 'Identity/get', {'accountId': account})[1]['list']), 100)
        for ids in [None, [], [f['address']['id']]]:
            self.get_error(token, 'Identity/get', {'accountId': account, 'ids': ids}, 'tooManyIdentities')
        self.get_error(token, 'Identity/get', {'accountId': account, 'ids': [f['address']['id']] * 101}, 'requestTooLarge')

    def test_106_submission_all_count_error_is_distinct_from_source_budget(self):
        f = self.compose_fixture()
        draft, _ = self.save_draft(f)
        job, _ = self.submit(f, draft)
        self.job_status(f, job, 'delivered')
        # Terminal synthetic history only; these clones enqueue no deliveries.
        for number in [99, 1]:
            self.sql("INSERT INTO engine_submissions SELECT (jsonb_populate_record(NULL::engine_submissions,to_jsonb(s)||jsonb_build_object('id',gen_random_uuid()))).* FROM engine_submissions s CROSS JOIN generate_series(1," + str(number) + ") g WHERE s.id='" + job + "';")
            args = {'accountId': f['sender']['id'], 'properties': ['id']}
            if number == 99:
                result = self.jmap(f['tokens'][0], 'EmailSubmission/get', args)
                self.assertEqual(result[0], 'EmailSubmission/get', result)
                self.assertEqual(len(result[1]['list']), 100)
                self.assertEqual(result[1]['notFound'], [])
            else:
                self.get_error(f['tokens'][0], 'EmailSubmission/get', args, 'requestTooLarge')
                self.assertEqual(self.jmap(f['tokens'][0], 'EmailSubmission/get', {**args, 'ids': [job]})[1]['list'], [{'id': job}])

    def test_107_get_body_limit_accepts_integral_json_number_spellings_only(self):
        f = self.compose_fixture()
        token, account = f['tokens'][0], f['sender']['id']
        message = self.cache_import(f, 'Subject: Number forms\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nAéB'.encode())
        large = self.cache_import(f, b'Subject: Number preview limit\r\n\r\n' + b'B' * 70000)
        before = self.jmap(token, 'Email/get', {'accountId': account, 'ids': [], 'properties': []})[1]
        def number(literal, body=False, identity=None):
            args = {'accountId': account, 'ids': [identity or message['id']] if body else [], 'properties': ['bodyValues'] if body else ['id']}
            if body:
                args['fetchTextBodyValues'] = True
            encoded = json.dumps(args)[:-1] + ',"maxBodyValueBytes":' + literal + '}'
            raw = ('{"using":["urn:ietf:params:jmap:core","urn:kurriermail:params:jmap:mail-preview"],"methodCalls":[["Email/get",' + encoded + ',"number"]]}').encode()
            status, result = self.call('POST', '/jmap', raw=raw, token=token)
            self.assertEqual(status, 200, literal)
            return result['methodResponses'][0]
        for literal in ['1', '1.0', '1e0', '100e-2']:
            result = number(literal)
            self.assertEqual(result[0], 'Email/get', (literal, result))
            self.assertEqual(result[1]['list'], [])
            result = number(literal, True)
            self.assertEqual(result[0], 'Email/get', (literal, result))
            self.assertEqual(result[1]['list'][0]['bodyValues']['1']['value'], 'A')
            self.assertTrue(result[1]['list'][0]['bodyValues']['1']['isTruncated'])
        for literal in ['0', '0.0', '0e0', '-0.0', '9007199254740991', '9007199254740991.0', '9007199254740991e0']:
            result = number(literal)
            self.assertEqual(result[0], 'Email/get', (literal, result))
            result = number(literal, True, large['id'])
            self.assertEqual(result[0], 'Email/get', (literal, result))
            value = result[1]['list'][0]['bodyValues']['1']
            self.assertEqual(value['value'], 'B' * 65536)
            self.assertTrue(value['isTruncated'])
        for literal in ['1.5', '1e-1', '-1', '-1.0', '-1e0', '9007199254740992', '9007199254740992.0', '9007199254740992e0', '"1"', 'true', 'null']:
            result = number(literal)
            self.assertEqual(result[:2], ['error', {'type': 'invalidArguments'}], (literal, result))
        self.assertEqual(self.jmap(token, 'Email/get', {'accountId': account, 'ids': [], 'properties': []})[1], before)
