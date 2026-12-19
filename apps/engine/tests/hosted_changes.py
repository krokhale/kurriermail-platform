"""Existing-journal changes boundaries in disposable hosted fixtures; no provider calls."""
import base64
import hashlib
import json
import uuid


def state_token(account, kind, counter):
    return base64.urlsafe_b64encode(f'v1:{account}:{kind}:{counter}'.encode()).rstrip(b'=').decode()


class ChangesCases:
    def change_state(self, f, kind, account=None, **fields):
        return self.jmap(f['tokens'][0], kind + '/get', {
            'accountId': account or f['sender']['id'], 'ids': [], 'properties': [], **fields})[1]['state']

    def delta(self, f, kind, since, account=None, **fields):
        result = self.jmap(f['tokens'][0], kind + '/changes', {
            'accountId': account or f['sender']['id'], 'sinceState': since, **fields})
        self.assertEqual(result[0], kind + '/changes', result)
        self.assertEqual(result[1]['oldState'], since)
        self.assertEqual(result[1]['accountId'], account or f['sender']['id'])
        if kind == 'Mailbox':
            self.assertIsNone(result[1]['updatedProperties'])
        else:
            self.assertNotIn('updatedProperties', result[1])
        return result[1]

    def delta_error(self, f, kind, fields, expected):
        result = self.jmap(f['tokens'][0], kind + '/changes', {'accountId': f['sender']['id'], **fields})
        self.assertEqual(result[0], 'error', result)
        self.assertEqual(result[1]['type'], expected, result)

    def test_113_changes_strict_arguments_numbers_and_native_account_policy(self):
        f = self.compose_fixture()
        self.cache_import(f, b'Subject: Changes boundary\r\n\r\nBody')
        account, token = f['sender']['id'], f['tokens'][0]
        preview = self.call('GET', '/jmap/session', token=token)[1]['capabilities']['urn:kurriermail:params:jmap:mail-preview']
        self.assertTrue(preview['features']['durableChanges'])
        self.assertEqual(preview['maxChangesIds'], 1000)
        self.assertEqual(preview['maxChangesJournalRows'], 10000)
        for kind in ['Email', 'Mailbox', 'Thread']:
            since = self.change_state(f, kind)
            expected = self.delta(f, kind, since)
            self.assertEqual(expected, self.delta(f, kind, since, maxChanges=None))
            for number in ['1', '1.0', '1e0', '1001', '9007199254740991', '9007199254740991.0']:
                args = json.dumps({'accountId': account, 'sinceState': since})[:-1] + ',"maxChanges":' + number + '}'
                raw = ('{"using":["urn:ietf:params:jmap:core","urn:kurriermail:params:jmap:mail-preview"],"methodCalls":[["' + kind + '/changes",' + args + ',"number"]]}').encode()
                code, body = self.call('POST', '/jmap', raw=raw, token=token)
                self.assertEqual(code, 200)
                self.assertEqual(body['methodResponses'][0][0], kind + '/changes', (number, body))
                self.assertEqual(body['methodResponses'][0][1], expected)
            for value in [0, -0.0, -1, 1.5, 9007199254740992, True, '1', [], {}]:
                self.delta_error(f, kind, {'sinceState': since, 'maxChanges': value}, 'invalidArguments')
            for fields in [{'sinceState': None}, {'sinceState': False}, {'sinceState': []}, {'sinceState': since, 'extra': None}, {'sinceState': 'é' * 1025}]:
                self.delta_error(f, kind, fields, 'invalidArguments')
            self.delta_error(f, kind, {'sinceState': 'é' * 1024}, 'cannotCalculateChanges')
            self.delta_error(f, kind, {'sinceState': '', 'accountId': account.replace('-', '')}, 'accountNotFound')
            if account.upper() != account:
                self.delta_error(f, kind, {'sinceState': '', 'accountId': account.upper()}, 'accountNotFound')
            self.delta_error(f, kind, {'sinceState': since, 'accountId': 'bad id'}, 'invalidArguments')
            missing = self.jmap(token, kind + '/changes', {'accountId': account})
            self.assertEqual(missing[1]['type'], 'invalidArguments')

    def test_114_changes_empty_net_pages_continue_and_native_lifecycle_is_coalesced(self):
        for kind in ['Email', 'Mailbox', 'Thread']:
            f = self.compose_fixture()
            account, token = f['sender']['id'], f['tokens'][0]
            since = self.change_state(f, kind)
            if kind == 'Mailbox':
                first = self.jmap(token, 'Mailbox/set', {'accountId': account, 'create': {'a': {'name': 'Transient'}}})[1]['created']['a']['id']
                self.jmap(token, 'Mailbox/set', {'accountId': account, 'destroy': [first]})
                second = self.jmap(token, 'Mailbox/set', {'accountId': account, 'create': {'b': {'name': 'Survivor'}}})[1]['created']['b']['id']
            else:
                first = self.cache_import(f, b'Subject: Transient\r\n\r\nTransient body')
                self.jmap(token, 'Email/set', {'accountId': account, 'destroy': [first['id']]})
                second = self.cache_import(f, b'Subject: Survivor\r\n\r\nSurviving body')
                second = second['id' if kind == 'Email' else 'threadId']
            page = self.delta(f, kind, since, maxChanges=1)
            self.assertEqual([page['created'], page['updated'], page['destroyed']], [[], [], []])
            self.assertTrue(page['hasMoreChanges'])
            self.assertNotEqual(page['newState'], since)
            self.assertEqual(page, self.delta(f, kind, since, maxChanges=1))
            final = self.delta(f, kind, page['newState'], maxChanges=1)
            self.assertEqual(final['created'], [second])
            self.assertEqual(final['updated'], [])
            self.assertEqual(final['destroyed'], [])
            self.assertFalse(final['hasMoreChanges'])
            self.assertEqual(final['newState'], self.change_state(f, kind))
            stable = self.delta(f, kind, final['newState'], maxChanges=1)
            self.assertEqual(stable['oldState'], stable['newState'])
            self.assertFalse(stable['hasMoreChanges'])
            self.assertEqual([stable['created'], stable['updated'], stable['destroyed']], [[], [], []])

    def test_115_changes_all_issued_producer_tokens_copy_replay_and_sse_remain_valid(self):
        f = self.compose_fixture()
        account, token = f['sender']['id'], f['tokens'][0]
        tokens = [(account, kind, self.change_state(f, kind)) for kind in ['Email', 'Mailbox', 'Thread']]
        connection, response = self.open_events(token, 'types=Email,Mailbox,Thread&closeafter=state&ping=0')
        try:
            event, value = self.read_event(response)
            self.assertEqual(event, 'state')
            tokens += [(account, kind, cursor) for kind, cursor in value['changed'][account].items()]
            self.assertEqual(response.read(), b'')
        finally:
            connection.close()
        raw = b'Subject: Producer states\r\nMessage-ID: <producer@example.invalid>\r\n\r\nExact producer bytes\r\n'
        code, upload = self.call('POST', '/jmap/upload/' + account, raw=raw, token=token, extra_headers={'Content-Type': 'message/rfc822'})
        self.assertEqual(code, 201)
        imported = self.jmap(token, 'Email/import', {'accountId': account, 'emails': {'source': {'blobId': upload['blobId'], 'mailboxIds': {f['roles']['inbox']: True}}}})[1]
        source = imported['created']['source']
        tokens += [(account, 'Email', imported[key]) for key in ['oldState', 'newState']]
        for fields in [{'properties': ['id', 'subject']}, {'ids': [source['id']]}, {'properties': ['id', 'header:Subject:asText']}, {'ids': None}]:
            value = self.jmap(token, 'Email/get', {'accountId': account, **fields})[1]
            tokens.append((account, 'Email', value['state']))
        patch = self.jmap(token, 'Email/set', {'accountId': account, 'update': {source['id']: {'keywords/$flagged': True}}})[1]
        tokens += [(account, 'Email', patch[key]) for key in ['oldState', 'newState']]
        box = self.jmap(token, 'Mailbox/set', {'accountId': account, 'create': {'test': {'name': 'Token producer'}}})[1]
        tokens += [(account, 'Mailbox', box[key]) for key in ['oldState', 'newState']]
        draft_args = self.draft_args(f)
        draft, saved = self.save_draft(f, draft_args)
        self.assertEqual(self.jmap(token, 'Email/set', draft_args)[1], saved)
        tokens += [(account, 'Email', saved[key]) for key in ['oldState', 'newState']]
        replacement_args = self.draft_args(f, subject='Replacement producer')
        replacement_args.update(kurrierReplaceDraftId=draft['id'], ifInState=self.change_state(f, 'Email'))
        _, replacement = self.save_draft(f, replacement_args)
        tokens += [(account, 'Email', replacement[key]) for key in ['oldState', 'newState']]
        target = f['targets'][0]['id']
        self.put(f['prefix'] + '/accounts/' + target + '/grants/' + f['people'][0]['id'], {'read': True, 'modify': True, 'sendAsAddressIds': []})
        folder = next(v['id'] for v in self.jmap(token, 'Mailbox/get', {'accountId': target})[1]['list'] if v['role'] == 'inbox')
        args = {'fromAccountId': account, 'accountId': target, 'kurrierClientMutationId': str(uuid.uuid4()), 'create': {'copy': {'id': source['id'], 'mailboxIds': {folder: True}}}, 'onSuccessDestroyOriginal': True, 'destroyFromIfInState': self.change_state(f, 'Email')}
        copied = self.copy_batch(token, args)
        self.assertEqual([v[0] for v in copied['methodResponses']], ['Email/copy', 'Email/set'])
        self.assertEqual(self.copy_batch(token, args), copied)
        for item in copied['methodResponses']:
            tokens += [(item[1]['accountId'], 'Email', item[1][key]) for key in ['oldState', 'newState']]
        new = copied['methodResponses'][0][1]['created']['copy']
        self.assertEqual(self.raw_download(token, target, new['blobId']), (200, raw))
        before = hashlib.sha256(self.sql("SELECT row_to_json(c)::text FROM engine_changes c WHERE account_id IN ('" + account + "','" + target + "') ORDER BY account_id,state,object_type,object_id").encode()).hexdigest()
        for owner, kind, cursor in tokens:
            result = self.delta(f, kind, cursor, account=owner, maxChanges=1000)
            self.assertFalse(result['hasMoreChanges'])
        after = hashlib.sha256(self.sql("SELECT row_to_json(c)::text FROM engine_changes c WHERE account_id IN ('" + account + "','" + target + "') ORDER BY account_id,state,object_type,object_id").encode()).hexdigest()
        self.assertEqual(before, after)
        self.assertEqual(self.raw_download(token, target, new['blobId']), (200, raw))

    def test_116_changes_canonical_checkpoint_validation_and_current_read_precedence(self):
        f = self.compose_fixture()
        account = f['sender']['id']
        for kind in ['Email', 'Mailbox', 'Thread']:
            for bad in ['', 'invalid', state_token(str(uuid.uuid4()), kind, 0), state_token(account, 'Identity', 0), state_token(account, 'query-v3-Email', 0), state_token(account, kind, '+0'), state_token(account, kind, '00'), state_token(account, kind, '-0'), state_token(account, kind, 9223372036854775807)]:
                self.delta_error(f, kind, {'sinceState': bad}, 'cannotCalculateChanges')
        # Mailbox-only checkpoint creates a real gap in the Email/Thread clock.
        self.cache_import(f, b'Subject: Before gap\r\n\r\nOne')
        box = self.jmap(f['tokens'][0], 'Mailbox/set', {'accountId': account, 'create': {'gap': {'name': 'Gap'}}})[1]
        gap = int(base64.urlsafe_b64decode(box['newState'] + '===').decode().rsplit(':', 1)[1])
        self.cache_import(f, b'Subject: After gap\r\n\r\nTwo')
        for kind in ['Email', 'Thread']:
            self.assertEqual(self.sql("SELECT count(*) FROM engine_changes WHERE account_id='" + account + "' AND object_type='" + kind + "' AND state=" + str(gap)), '0')
            self.delta_error(f, kind, {'sinceState': state_token(account, kind, gap)}, 'cannotCalculateChanges')
        owner = f['people'][0]['id']
        self.put(f['prefix'] + '/accounts/' + account + '/grants/' + owner, {'read': True, 'modify': False, 'sendAsAddressIds': []})
        for kind in ['Email', 'Mailbox', 'Thread']:
            current = self.change_state(f, kind)
            self.delta(f, kind, current)
        self.put(f['prefix'] + '/accounts/' + account + '/grants/' + owner, {'read': False, 'modify': False, 'sendAsAddressIds': []})
        for kind in ['Email', 'Mailbox', 'Thread']:
            for bad in ['', 'invalid', state_token(account, kind, 0)]:
                self.delta_error(f, kind, {'sinceState': bad}, 'accountNotFound')

    def test_117_changes_return_bound_atomic_checkpoints_and_raw_interval_capacity(self):
        for kind in ['Email', 'Mailbox', 'Thread']:
            f = self.compose_fixture()
            account = f['sender']['id']
            since = self.change_state(f, kind)
            start = int(self.sql("SELECT change_state FROM engine_accounts WHERE id='" + account + "'"))
            # Synthetic destroyed-history rows need no live object association.
            # This bounded test uses the REAL journal schema/PK without10000 RPCs.
            self.sql("INSERT INTO engine_changes(account_id,state,object_type,object_id,change_kind) SELECT '" + account + "'," + str(start) + "+n,'" + kind + "',gen_random_uuid(),'destroyed' FROM generate_series(1,1001) n; UPDATE engine_accounts SET change_state=" + str(start + 1001) + " WHERE id='" + account + "';")
            first = self.delta(f, kind, since, maxChanges=9000)
            self.assertEqual(len(first['destroyed']), 1000)
            self.assertTrue(first['hasMoreChanges'])
            final = self.delta(f, kind, first['newState'], maxChanges=9000)
            self.assertEqual(len(final['destroyed']), 1)
            self.assertFalse(final['hasMoreChanges'])
            atomic_cursor = final['newState']
            atomic_at = start + 1002
            self.sql("INSERT INTO engine_changes(account_id,state,object_type,object_id,change_kind) SELECT '" + account + "'," + str(atomic_at) + ",'" + kind + "',gen_random_uuid(),'destroyed' FROM generate_series(1,2); UPDATE engine_accounts SET change_state=" + str(atomic_at) + " WHERE id='" + account + "';")
            self.delta_error(f, kind, {'sinceState': atomic_cursor, 'maxChanges': 1}, 'cannotCalculateChanges')
            complete = self.delta(f, kind, atomic_cursor, maxChanges=2)
            self.assertEqual(len(complete['destroyed']), 2)
            wide_start = atomic_at
            cursor = complete['newState']
            repeated = str(uuid.uuid4())
            self.sql("INSERT INTO engine_changes(account_id,state,object_type,object_id,change_kind) SELECT '" + account + "'," + str(wide_start) + "+n,'" + kind + "','" + repeated + "','updated' FROM generate_series(1,10000) n; UPDATE engine_accounts SET change_state=" + str(wide_start + 10000) + " WHERE id='" + account + "';")
            accepted = self.delta(f, kind, cursor, maxChanges=1)
            self.assertEqual(accepted['updated'], [repeated])
            self.assertFalse(accepted['hasMoreChanges'])
            self.sql("INSERT INTO engine_changes(account_id,state,object_type,object_id,change_kind) VALUES('" + account + "'," + str(wide_start + 10001) + ",'" + kind + "','" + repeated + "','updated'); UPDATE engine_accounts SET change_state=" + str(wide_start + 10001) + " WHERE id='" + account + "';")
            self.delta_error(f, kind, {'sinceState': cursor, 'maxChanges': 1000}, 'cannotCalculateChanges')
            self.assertEqual(self.delta(f, kind, accepted['newState'], maxChanges=1)['updated'], [repeated])
