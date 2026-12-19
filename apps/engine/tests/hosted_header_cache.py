"""Canonical new writes and local reply provenance; synthetic fixtures, no sends."""
import copy
import email.parser
import email.policy
import uuid


class HeaderCacheCases:
    def cache_import(self, f, raw):
        account, token = f['sender']['id'], f['tokens'][0]
        code, upload = self.call('POST', '/jmap/upload/' + account, raw=raw,
                                 token=token, extra_headers={'Content-Type': 'message/rfc822'})
        self.assertEqual(code, 201)
        result = self.jmap(token, 'Email/import', {'accountId': account, 'emails': {
            'source': {'blobId': upload['blobId'], 'mailboxIds': {f['roles']['inbox']: True}}}})
        self.assertEqual(result[0], 'Email/import', result)
        return result[1]['created']['source']

    def cache_context(self, f, message):
        return self.jmap(f['tokens'][0], 'Email/get', {'accountId': f['sender']['id'],
            'ids': [message['id']], 'properties': ['id', 'kurrierReplyContext']})[1]['list'][0]['kurrierReplyContext']

    def cache_replace(self, f, message, **fields):
        args = self.draft_args(f, **fields)
        args.update(kurrierReplaceDraftId=message['id'], ifInState=self.jmap(f['tokens'][0],
            'Email/get', {'accountId': f['sender']['id'], 'ids': [], 'properties': ['id']})[1]['state'])
        return self.save_draft(f, args)[0]

    def test_97_canonical_conveniences_match_header_forms_and_default_context_is_absent(self):
        f = self.compose_fixture()
        raw = ('Subject: Legacy header first\r\nSubject: =?utf-8?Q?caf=C3=A9?=\r\n'
               'From: First <first@example.invalid>\r\nFrom: Last <last@example.invalid>\r\n'
               'Message-ID: <first@example.invalid>\r\nMessage-ID: <last@example.invalid>\r\n'
               'Date: Sat, 31 Dec 2016 23:59:60 +0000\r\n\r\nHeader fixture body').encode()
        source = self.cache_import(f, raw)
        names = [('subject', 'Subject:asText'), ('from', 'From:asAddresses'), ('to', 'To:asAddresses'),
                 ('cc', 'Cc:asAddresses'), ('bcc', 'Bcc:asAddresses'), ('replyTo', 'Reply-To:asAddresses'),
                 ('sender', 'Sender:asAddresses'), ('messageId', 'Message-ID:asMessageIds'),
                 ('inReplyTo', 'In-Reply-To:asMessageIds'), ('references', 'References:asMessageIds'), ('sentAt', 'Date:asDate')]
        fields = [key for key, _ in names] + ['header:' + value for _, value in names]
        value = self.jmap(f['tokens'][0], 'Email/get', {'accountId': f['sender']['id'],
            'ids': [source['id']], 'properties': fields})[1]['list'][0]
        for key, selector in names:
            self.assertEqual(value[key], value['header:' + selector])
        self.assertEqual(value['subject'], 'café')
        self.assertEqual(value['messageId'], ['last@example.invalid'])
        self.assertEqual(value['sentAt'], '2016-12-31T23:59:60Z')
        parsed=self.parse_call(f['tokens'][0],f['sender']['id'],[source['blobId']],properties=[key for key,_ in names])[1]['parsed'][source['blobId']]
        for key,_ in names:self.assertEqual(parsed[key],value[key])
        default = self.jmap(f['tokens'][0], 'Email/get', {'accountId': f['sender']['id'], 'ids': [source['id']]})[1]['list'][0]
        self.assertNotIn('kurrierReplyContext', default)
        self.assertIsNone(self.cache_context(f, source))
        self.assertEqual(self.raw_download(f['tokens'][0], f['sender']['id'], source['blobId']), (200, raw))

    def test_98_parent_context_bridges_local_canonical_namespace_and_survives_replacement(self):
        f = self.compose_fixture()
        parent = self.cache_import(f, b'Subject: Legacy namespace\r\nSubject: =?utf-8?Q?Caf=C3=A9?=\r\nMessage-ID: <legacy@example.invalid>\r\nMessage-ID: <canonical@example.invalid>\r\n\r\nBody')
        prepared = self.jmap(f['tokens'][0], 'Email/prepareReply', {'accountId': f['sender']['id'], 'emailId': parent['id']})[1]
        self.assertEqual(prepared['kurrierReplyContext'], {'parentEmailId': parent['id']})
        fields = {key: prepared[key] for key in ['subject', 'inReplyTo', 'references']}
        args = self.draft_args(f, **fields, kurrierReplyContext=prepared['kurrierReplyContext'])
        draft, _ = self.save_draft(f, args)
        self.assertEqual(draft['threadId'], parent['threadId'])
        initial = copy.deepcopy(draft)
        raw = self.raw_download(f['tokens'][0], f['sender']['id'], draft['blobId'])[1]
        message_id = str(email.parser.BytesParser(policy=email.policy.default).parsebytes(raw)['Message-ID'])
        self.assertNotIn('legacy@example.invalid', message_id)
        self.assertEqual(self.cache_context(f, draft), prepared['kurrierReplyContext'])
        # Omission inherits; decomposed canonical subject must retain preference.
        draft = self.cache_replace(f, draft, **{**fields, 'subject': 'Re: Cafe\u0301'})
        self.assertEqual(draft['threadId'], parent['threadId'])
        draft = self.cache_replace(f, draft, **{**fields, 'subject': 'A different subject'})
        self.assertNotEqual(draft['threadId'], parent['threadId'])
        self.assertEqual(self.cache_context(f, draft), prepared['kurrierReplyContext'])
        draft = self.cache_replace(f, draft, **fields)
        self.assertEqual(draft['threadId'], parent['threadId'])
        raw = self.raw_download(f['tokens'][0], f['sender']['id'], draft['blobId'])[1]
        self.assertEqual(str(email.parser.BytesParser(policy=email.policy.default).parsebytes(raw)['Message-ID']), message_id)
        # Altered inherited ancestry clears provenance, without a hidden marker.
        draft = self.cache_replace(f, draft, subject=fields['subject'], inReplyTo=[], references=[])
        self.assertIsNone(self.cache_context(f, draft))
        # Completed replay returns its immutable metadata and resurrects nothing.
        self.assertEqual(self.save_draft(f, args)[0], initial)
        self.assertIn(initial['id'], self.jmap(f['tokens'][0], 'Email/get', {'accountId': f['sender']['id'], 'ids': [initial['id']], 'properties': ['id']})[1]['notFound'])

    def test_99_context_errors_deleted_parent_and_zero_id_provenance(self):
        f = self.compose_fixture()
        parent = self.cache_import(f, b'Subject: no ID parent\r\n\r\nBody')
        prepared = self.jmap(f['tokens'][0], 'Email/prepareReply', {'accountId': f['sender']['id'], 'emailId': parent['id']})[1]
        fields = {key: prepared[key] for key in ['subject', 'inReplyTo', 'references']}
        self.assertEqual(fields['inReplyTo'], [])
        draft, _ = self.save_draft(f, self.draft_args(f, **fields, kurrierReplyContext=prepared['kurrierReplyContext']))
        self.assertEqual(draft['threadId'], parent['threadId'])
        deleted = self.jmap(f['tokens'][0], 'Email/set', {'accountId': f['sender']['id'], 'destroy': [parent['id']]})
        self.assertEqual(deleted[1]['destroyed'], [parent['id']])
        self.assertIsNone(self.cache_context(f, draft))
        bad = self.draft_args(f, **fields, kurrierReplyContext=prepared['kurrierReplyContext'])
        bad.update(kurrierReplaceDraftId=draft['id'], ifInState=deleted[1]['newState'])
        rejected = self.jmap(f['tokens'][0], 'Email/set', bad)[1]
        self.assertEqual(rejected['notCreated'], {'draft': {'type': 'invalidReplyContext'}})
        self.assertEqual(rejected['destroyed'], [])
        stale=copy.deepcopy(bad);stale['kurrierClientMutationId']=str(uuid.uuid4());stale['ifInState']='stale'
        self.assertEqual(self.jmap(f['tokens'][0],'Email/set',stale)[1]['type'],'stateMismatch')
        inherited = self.cache_replace(f, draft, **fields)
        self.assertEqual(inherited['threadId'], draft['threadId'])
        forked = self.cache_replace(f, inherited, **{**fields, 'subject': 'Changed after deletion'})
        self.assertNotEqual(forked['threadId'], draft['threadId'])
        self.assertIsNone(self.cache_context(f, forked))
        cleared = self.cache_replace(f, forked, **fields, kurrierReplyContext=None)
        self.assertIsNone(self.cache_context(f, cleared))
        for context in [{'parentEmailId': str(uuid.uuid4())}, {'parentEmailId': f['targets'][0]['id']}, {'parentEmailId': parent['id'], 'threadId': parent['threadId']}]:
            result = self.jmap(f['tokens'][0], 'Email/set', self.draft_args(f, **fields, kurrierReplyContext=context))[1]
            self.assertEqual(result['notCreated']['draft']['type'], 'invalidReplyContext')

    def test_100_canonical_sent_at_order_uses_instants_leap_positions_and_uuid_ties(self):
        f = self.compose_fixture()
        dated = []
        for value in ['Sat, 31 Dec 2016 23:59:59 +0000', 'Sat, 31 Dec 2016 23:59:60 +0000',
                      'Sun, 1 Jan 2017 00:59:60 +0100', 'Sun, 1 Jan 2017 00:00:00 +0000']:
            dated.append(self.cache_import(f, ('Date: ' + value + '\r\n\r\nBody').encode()))
        absent = self.cache_import(f, b'\r\nBody')
        expected = [absent['id'], dated[0]['id'], *sorted([dated[1]['id'], dated[2]['id']]), dated[3]['id']]
        query = {'accountId': f['sender']['id'], 'sort': [{'property': 'sentAt', 'isAscending': True}]}
        result = self.jmap(f['tokens'][0], 'Email/query', query)[1]
        self.assertEqual(result['ids'], expected)
        query['sort'][0]['isAscending'] = False
        self.assertEqual(self.jmap(f['tokens'][0], 'Email/query', query)[1]['ids'],
                         [dated[3]['id'], *sorted([dated[1]['id'], dated[2]['id']]), dated[0]['id'], absent['id']])

    def test_101_copy_clones_canonical_projection_and_frozen_namespace_without_context(self):
        f = self.compose_fixture()
        parent = self.cache_import(f, b'Subject: Legacy namespace\r\nSubject: Canonical read\r\nMessage-ID: <legacy@example.invalid>\r\nMessage-ID: <canonical@example.invalid>\r\n\r\nBody')
        prepared = self.jmap(f['tokens'][0], 'Email/prepareReply', {'accountId': f['sender']['id'], 'emailId': parent['id']})[1]
        fields = {key: prepared[key] for key in ['subject', 'inReplyTo', 'references']}
        draft, _ = self.save_draft(f, self.draft_args(f, **fields, kurrierReplyContext=prepared['kurrierReplyContext']))
        target = f['targets'][0]['id']
        folder = next(row['id'] for row in self.jmap(f['tokens'][1], 'Mailbox/get', {'accountId': target})[1]['list'] if row['role'] == 'inbox')
        args = {'accountId': target, 'fromAccountId': f['sender']['id'], 'kurrierClientMutationId': str(uuid.uuid4()),
                'create': {'one': {'id': draft['id'], 'mailboxIds': {folder: True}}, 'two': {'id': draft['id'], 'mailboxIds': {folder: True}}}}
        copied = self.jmap(f['tokens'][1], 'Email/copy', args)[1]['created']
        self.assertEqual(copied['one']['threadId'], copied['two']['threadId'])
        self.assertNotEqual(copied['one']['threadId'], draft['threadId'])
        values = self.jmap(f['tokens'][1], 'Email/get', {'accountId': target, 'ids': [v['id'] for v in copied.values()],
            'properties': ['subject', 'kurrierReplyContext']})[1]['list']
        self.assertTrue(all(v['subject'] == fields['subject'] and v['kurrierReplyContext'] is None for v in values))
        self.assertEqual(self.raw_download(f['tokens'][1], target, copied['one']['blobId'])[1],
                         self.raw_download(f['tokens'][0], f['sender']['id'], draft['blobId'])[1])
