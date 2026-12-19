"""Real hosted compose/queue journeys, mixed into the isolated PostgreSQL fixture."""
import concurrent.futures
import email.policy
import email.parser
import time
import uuid


class SubmissionCases:
    def compose_fixture(self):
        tenant, people, sender, address = self.fixture()
        prefix = '/v1/tenants/' + tenant['id']
        tokens = [self.token('delegation', {'sub': p['authSubject'], 'tenantId': tenant['id']}) for p in people]
        targets, addresses = [], []
        for n in range(2):
            target = self.put(prefix + '/accounts/recipient' + str(n), {'displayName': 'Recipient', 'active': True})
            target_address = self.put(prefix + '/addresses/recipient' + str(n), {'accountId': target['id'], 'email': uuid.uuid4().hex + '@engine.test', 'active': True})
            self.put(prefix + '/accounts/' + target['id'] + '/grants/' + people[n + 1]['id'], {'read': True, 'modify': True, 'sendAsAddressIds': [target_address['id']]})
            targets.append(target)
            addresses.append(target_address)
        roles = {r['role']: r['id'] for r in self.jmap(tokens[0], 'Mailbox/get', {'accountId': sender['id'], 'ids': None})[1]['list']}
        return {'tenant': tenant, 'people': people, 'sender': sender, 'address': address, 'tokens': tokens, 'targets': targets, 'addresses': addresses, 'roles': roles, 'prefix': prefix}

    def draft_args(self, f, **fields):
        body = {'from': [{'email': f['address']['email'], 'name': 'Café Sender'}],
                'to': [{'email': f['addresses'][0]['email']}], 'subject': 'Synthetic compose',
                'textBody': [{'partId': 'text', 'type': 'text/plain'}],
                'bodyValues': {'text': {'value': 'Compose body café\nSecond line.'}},
                'mailboxIds': {f['roles']['drafts']: True}, 'keywords': {'$draft': True}}
        body.update(fields)
        return {'accountId': f['sender']['id'], 'kurrierClientMutationId': str(uuid.uuid4()), 'create': {'draft': body}}

    def save_draft(self, f, args=None):
        args = args or self.draft_args(f)
        response = self.jmap(f['tokens'][0], 'Email/set', args)
        self.assertEqual(response[0], 'Email/set', response)
        self.assertIn('draft', response[1]['created'])
        return response[1]['created']['draft'], response[1]

    def send_args(self, f, draft, **extra):
        return {'accountId': f['sender']['id'], 'kurrierClientMutationId': str(uuid.uuid4()),
                'create': {'send': {'emailId': draft['id'], 'identityId': f['address']['id']}},
                'onSuccessUpdateEmail': {'#send': {'mailboxIds/' + f['roles']['drafts']: None,
                                                   'mailboxIds/' + f['roles']['sent']: True, 'keywords/$draft': None}}, **extra}

    def send_call(self, f, args, token=None, expected_status=200):
        body = {'using': ['urn:ietf:params:jmap:core', 'urn:kurriermail:params:jmap:mail-preview'], 'methodCalls': [['EmailSubmission/set', args, 'send-request']]}
        status, value = self.call('POST', '/jmap', body, token=token or f['tokens'][0])
        self.assertEqual(status, expected_status)
        if expected_status != 200:
            return value
        return value['methodResponses']

    def submit(self, f, draft, args=None, token=None):
        result = self.send_call(f, args or self.send_args(f, draft), token)
        self.assertEqual(result[0][0], 'EmailSubmission/set', result)
        self.assertEqual([r[0] for r in result], ['EmailSubmission/set', 'Email/set'])
        self.assertIn(draft['id'], result[1][1]['updated'])
        return result[0][1]['created']['send']['id'], result

    def job_status(self, f, job, expected, token=None):
        deadline = time.monotonic() + 8
        while True:
            result = self.jmap(token or f['tokens'][0], 'EmailSubmission/get', {'accountId': f['sender']['id'], 'ids': [job]})
            self.assertEqual(result[0], 'EmailSubmission/get', result)
            value = result[1]['list'][0]
            if value['kurrierDelivery']['status'] == expected:
                return value
            self.assertLess(time.monotonic(), deadline, value)
            time.sleep(.1)

    def queue_barrier(self):
        self.sql("CREATE FUNCTION engine_test_queue_barrier() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN NEW.next_attempt_at=now()+interval '1 hour'; RETURN NEW; END $$; CREATE TRIGGER engine_test_queue_barrier BEFORE INSERT ON engine_submissions FOR EACH ROW EXECUTE FUNCTION engine_test_queue_barrier();")
        self.addCleanup(lambda: self.sql('DROP TRIGGER IF EXISTS engine_test_queue_barrier ON engine_submissions; DROP FUNCTION IF EXISTS engine_test_queue_barrier();'))

    def release_job(self, job):
        self.sql("UPDATE engine_submissions SET next_attempt_at=now() WHERE id='" + job + "'")

    def target_messages(self, f, n=0):
        return self.jmap(f['tokens'][n + 1], 'Email/query', {'accountId': f['targets'][n]['id'], 'limit': 100})[1]['ids']

    def test_31_identity_and_unicode_immutable_draft_creation(self):
        f = self.compose_fixture()
        identities = self.jmap(f['tokens'][0], 'Identity/get', {'accountId': f['sender']['id'], 'ids': None})[1]
        self.assertEqual([i['id'] for i in identities['list']], [f['address']['id']])
        self.assertFalse(identities['list'][0]['mayDelete'])
        self.assertEqual(self.jmap(f['tokens'][0], 'Identity/get', {'accountId': f['sender']['id'], 'ids': [], 'properties': ['id']})[1]['state'], identities['state'])
        draft, _ = self.save_draft(f)
        value = self.jmap(f['tokens'][0], 'Email/get', {'accountId': f['sender']['id'], 'ids': [draft['id']], 'fetchTextBodyValues': True})[1]['list'][0]
        self.assertEqual(value['subject'], 'Synthetic compose')
        self.assertEqual(value['from'][0]['name'], 'Café Sender')
        self.assertEqual(value['mailboxIds'], {f['roles']['drafts']: True})
        self.assertTrue(value['keywords']['$draft'])
        raw = self.raw_download(f['tokens'][0], f['sender']['id'], draft['blobId'])[1]
        parsed = email.parser.BytesParser(policy=email.policy.default).parsebytes(raw)
        self.assertEqual(parsed.get_body(preferencelist=('plain',)).get_content().replace('\r\n', '\n').strip(), 'Compose body café\nSecond line.')
        self.assertEqual(str(parsed['Subject']), 'Synthetic compose')
        self.assertIn('@kurriermail.local', str(parsed['Message-ID']))

    def test_32_draft_replace_stale_guard_and_exact_intent_replay(self):
        f = self.compose_fixture()
        old, saved = self.save_draft(f)
        args = self.draft_args(f, subject='Replacement')
        args.update(kurrierReplaceDraftId=old['id'], ifInState=saved['newState'])
        replacement, result = self.save_draft(f, args)
        self.assertNotEqual(replacement['id'], old['id'])
        self.assertEqual(result['destroyed'], [old['id']])
        self.assertEqual(self.save_draft(f, args)[0], replacement)
        changed = {**args, 'create': {'draft': {**args['create']['draft'], 'subject': 'Changed intent'}}}
        self.assertEqual(self.jmap(f['tokens'][0], 'Email/set', changed)[1]['type'], 'idempotencyConflict')
        stale = self.draft_args(f)
        stale.update(kurrierReplaceDraftId=replacement['id'], ifInState=saved['newState'])
        self.assertEqual(self.jmap(f['tokens'][0], 'Email/set', stale)[1]['type'], 'stateMismatch')
        value = self.jmap(f['tokens'][0], 'Email/get', {'accountId': f['sender']['id'], 'ids': [old['id'], replacement['id']]})[1]
        self.assertEqual(value['notFound'], [old['id']])
        self.assertEqual(value['list'][0]['subject'], 'Replacement')
        protected = self.draft_args(f)
        protected.update(kurrierReplaceDraftId=replacement['id'], ifInState=value['state'])
        self.sql("CREATE FUNCTION engine_test_draft_fault() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN IF NEW.action='email.draft.create' THEN RAISE EXCEPTION 'synthetic_draft_fault_marker'; END IF; RETURN NEW; END $$; CREATE TRIGGER engine_test_draft_fault BEFORE INSERT ON engine_audit FOR EACH ROW EXECUTE FUNCTION engine_test_draft_fault();")
        try:
            self.assertEqual(self.jmap(f['tokens'][0], 'Email/set', protected)[1]['type'], 'serverFail')
        finally:
            self.sql('DROP TRIGGER engine_test_draft_fault ON engine_audit; DROP FUNCTION engine_test_draft_fault();')
        self.assertEqual(self.jmap(f['tokens'][0], 'Email/get', {'accountId': f['sender']['id'], 'ids': [old['id'], replacement['id']]})[1], value)

    def test_33_attachment_integrity_ownership_and_compose_limits(self):
        f = self.compose_fixture()
        data = bytes(range(256)) * 512
        code, upload = self.call('POST', '/jmap/upload/' + f['sender']['id'], raw=data, token=f['tokens'][0], extra_headers={'Content-Type': 'application/octet-stream'})
        self.assertEqual(code, 201)
        args = self.draft_args(f, attachments=[{'blobId': upload['blobId'], 'type': 'application/octet-stream', 'name': 'café.bin'}])
        draft, _ = self.save_draft(f, args)
        raw = self.raw_download(f['tokens'][0], f['sender']['id'], draft['blobId'])[1]
        parsed = email.parser.BytesParser(policy=email.policy.default).parsebytes(raw)
        attachment = list(parsed.iter_attachments())[0]
        self.assertEqual(attachment.get_filename(), 'café.bin')
        self.assertEqual(attachment.get_payload(decode=True), data)
        _, foreign = self.call('POST', '/jmap/upload/' + f['sender']['id'], raw=b'Private peer bytes', token=f['tokens'][1], extra_headers={'Content-Type': 'application/octet-stream'})
        invalid = self.draft_args(f, attachments=[{'blobId': foreign['blobId'], 'type': 'text/plain', 'name': 'peer.txt'}])
        self.assertEqual(self.jmap(f['tokens'][0], 'Email/set', invalid)[0], 'error')
        too_long = self.draft_args(f, bodyValues={'text': {'value': 'x' * 32769}})
        self.assertEqual(self.jmap(f['tokens'][0], 'Email/set', too_long)[0], 'error')
        bad_header = self.draft_args(f, subject='Bad\r\nBcc: injected@engine.test')
        self.assertEqual(self.jmap(f['tokens'][0], 'Email/set', bad_header)[0], 'error')
        bad_address = self.draft_args(f, to=[{'email': 'bad\x00@engine.test'}])
        self.assertEqual(self.jmap(f['tokens'][0], 'Email/set', bad_address)[0], 'error')

    def test_34_internal_delivery_bcc_alias_dedup_and_sent_consistency(self):
        f = self.compose_fixture()
        alias = self.put(f['prefix'] + '/addresses/alias', {'accountId': f['targets'][0]['id'], 'email': uuid.uuid4().hex + '@engine.test', 'active': True})
        draft, _ = self.save_draft(f, self.draft_args(f, cc=[{'email': alias['email']}], bcc=[{'email': f['addresses'][1]['email']}]))
        original = self.raw_download(f['tokens'][0], f['sender']['id'], draft['blobId'])[1]
        job, _ = self.submit(f, draft)
        status = self.job_status(f, job, 'delivered')
        self.assertEqual(status['undoStatus'], 'final')
        sent = self.jmap(f['tokens'][0], 'Email/get', {'accountId': f['sender']['id'], 'ids': [draft['id']]})[1]['list'][0]
        self.assertEqual(sent['mailboxIds'], {f['roles']['sent']: True})
        self.assertNotIn('$draft', sent['keywords'])
        self.assertEqual(self.raw_download(f['tokens'][0], f['sender']['id'], draft['blobId'])[1], original)
        source = email.parser.BytesParser(policy=email.policy.default).parsebytes(original)
        self.assertIsNotNone(source['Bcc'])
        wires = []
        for n in range(2):
            ids = self.target_messages(f, n)
            self.assertEqual(len(ids), 1)
            wire = self.raw_download(f['tokens'][n + 1], f['targets'][n]['id'], 'e_' + ids[0])[1]
            parsed = email.parser.BytesParser(policy=email.policy.default).parsebytes(wire)
            self.assertIsNone(parsed['Bcc'])
            self.assertEqual(list(parsed.raw_items()), [(k, v) for k, v in source.raw_items() if k.lower() != 'bcc'])
            self.assertEqual(wire.split(b'\r\n\r\n', 1)[1], original.split(b'\r\n\r\n', 1)[1])
            wires.append(wire)
        self.assertEqual(wires[0], wires[1])
        self.assertEqual(self.sql("SELECT count(*) FROM engine_submission_deliveries WHERE submission_id='" + job + "'"), '2')
        self.assertEqual(self.jmap(f['tokens'][0], 'Email/get', {'accountId': f['targets'][0]['id'], 'ids': self.target_messages(f)})[1]['type'], 'accountNotFound')

    def test_35_concurrent_draft_and_submission_retry_create_once(self):
        f = self.compose_fixture()
        args = self.draft_args(f)
        with concurrent.futures.ThreadPoolExecutor(max_workers=6) as pool:
            results = list(pool.map(lambda _: self.jmap(f['tokens'][0], 'Email/set', args), range(6)))
        self.assertTrue(all(r[0] == 'Email/set' for r in results), results)
        self.assertEqual(len({r[1]['created']['draft']['id'] for r in results}), 1)
        draft = results[0][1]['created']['draft']
        sending = self.send_args(f, draft)
        with concurrent.futures.ThreadPoolExecutor(max_workers=6) as pool:
            sends = list(pool.map(lambda _: self.send_call(f, sending), range(6)))
        self.assertTrue(all(r[0][0] == 'EmailSubmission/set' for r in sends), sends)
        ids = {r[0][1]['created']['send']['id'] for r in sends}
        self.assertEqual(len(ids), 1)
        job = next(iter(ids))
        self.job_status(f, job, 'delivered')
        self.assertEqual(len(self.target_messages(f)), 1)
        self.assertEqual(self.sql("SELECT count(*) FROM engine_submissions WHERE account_id='" + f['sender']['id'] + "'"), '1')
        self.assertEqual(self.job_status(f, job, 'delivered', f['tokens'][1])['id'], job)

    def test_36_external_and_unauthorized_sender_rejected_before_queue(self):
        f = self.compose_fixture()
        draft, _ = self.save_draft(f, self.draft_args(f, cc=[{'email': 'outside@example.invalid'}]))
        result = self.send_call(f, self.send_args(f, draft))
        self.assertEqual(result[0][1]['notCreated']['send']['type'], 'invalidRecipients')
        self.assertEqual(self.sql("SELECT count(*) FROM engine_submissions WHERE account_id='" + f['sender']['id'] + "'"), '0')
        self.assertEqual(self.target_messages(f), [])
        before = self.jmap(f['tokens'][0], 'Email/get', {'accountId': f['sender']['id'], 'ids': [draft['id']]})[1]['list'][0]
        self.assertEqual(before['mailboxIds'], {f['roles']['drafts']: True})
        _, _, _, other_workspace = self.fixture()
        foreign_route = self.send_args(f, draft)
        foreign_route['create']['send']['envelope'] = {'mailFrom': {'email': f['address']['email']}, 'rcptTo': [{'email': other_workspace['email']}]}
        self.assertEqual(self.send_call(f, foreign_route)[0][1]['notCreated']['send']['type'], 'invalidRecipients')
        forged_envelope = self.send_args(f, draft)
        forged_envelope['create']['send']['envelope'] = {'mailFrom': {'email': f['addresses'][0]['email']}, 'rcptTo': [{'email': f['addresses'][0]['email']}]}
        self.assertEqual(self.send_call(f, forged_envelope)[0][1]['notCreated']['send']['type'], 'forbiddenMailFrom')
        raw = ('From: unauthorized@example.invalid\r\nTo: ' + f['addresses'][0]['email'] + '\r\nDate: Fri, 18 Dec 2026 19:00:00 +0000\r\nMessage-ID: <synthetic-from-check@engine.test>\r\nSubject: Sender check\r\n\r\nExact opaque body.\r\n').encode()
        _, upload = self.call('POST', '/jmap/upload/' + f['sender']['id'], raw=raw, token=f['tokens'][0], extra_headers={'Content-Type': 'message/rfc822'})
        imported = self.jmap(f['tokens'][0], 'Email/import', {'accountId': f['sender']['id'], 'emails': {'draft': {'blobId': upload['blobId'], 'mailboxIds': {f['roles']['drafts']: True}, 'keywords': {'$draft': True}}}})[1]['created']['draft']
        self.assertEqual(self.send_call(f, self.send_args(f, imported))[0][1]['notCreated']['send']['type'], 'forbiddenFrom')
        bad = self.send_args(f, draft)
        bad['create']['send']['identityId'] = f['addresses'][0]['id']
        self.assertEqual(self.send_call(f, bad)[0][1]['type'], 'forbidden')
        self.put(f['prefix'] + '/accounts/' + f['sender']['id'] + '/grants/' + f['people'][0]['id'], {'read': True, 'modify': True, 'sendAsAddressIds': []})
        self.assertEqual(self.jmap(f['tokens'][0], 'Identity/get', {'accountId': f['sender']['id'], 'ids': None})[1]['list'], [])
        self.assertEqual(self.send_call(f, self.send_args(f, draft))[0][1]['type'], 'forbidden')

    def test_37_queue_restart_source_deletion_and_terminal_replay(self):
        f = self.compose_fixture()
        self.queue_barrier()
        draft, _ = self.save_draft(f)
        sending = self.send_args(f, draft)
        job, original = self.submit(f, draft, sending)
        self.job_status(f, job, 'queued')
        self.jmap(f['tokens'][0], 'Email/set', {'accountId': f['sender']['id'], 'destroy': [draft['id']]})
        self.restart_hosted('submission-restart')
        self.release_job(job)
        self.job_status(f, job, 'delivered')
        self.assertEqual(self.send_call(f, sending), original)
        self.assertEqual(len(self.target_messages(f)), 1)
        received = self.target_messages(f)[0]
        self.jmap(f['tokens'][1], 'Email/set', {'accountId': f['targets'][0]['id'], 'destroy': [received]})
        self.assertEqual(self.send_call(f, sending), original)
        self.assertEqual(self.target_messages(f), [])
        self.assertEqual(self.sql("SELECT count(*) FROM engine_submission_deliveries WHERE submission_id='" + job + "'"), '1')

    def test_38_queued_revocation_fails_and_replay_never_reactivates(self):
        f = self.compose_fixture()
        self.queue_barrier()
        draft, _ = self.save_draft(f)
        sending = self.send_args(f, draft)
        job, original = self.submit(f, draft, sending)
        self.put(f['prefix'] + '/accounts/' + f['sender']['id'] + '/grants/' + f['people'][0]['id'], {'read': True, 'modify': True, 'sendAsAddressIds': []})
        self.release_job(job)
        status = self.job_status(f, job, 'failed', f['tokens'][1])
        self.assertEqual(status['kurrierDelivery']['errorCode'], 'permissionRevoked')
        self.assertEqual(self.target_messages(f), [])
        self.put(f['prefix'] + '/accounts/' + f['sender']['id'] + '/grants/' + f['people'][0]['id'], {'read': True, 'modify': True, 'sendAsAddressIds': [f['address']['id']]})
        self.assertEqual(self.send_call(f, sending), original)
        self.assertEqual(self.job_status(f, job, 'failed')['kurrierDelivery']['status'], 'failed')
        self.assertEqual(self.target_messages(f), [])
        self.put(f['prefix'] + '/members/' + f['people'][0]['id'], {'active': False})
        self.assertEqual(self.send_call(f, sending, expected_status=403)['error']['code'], 'forbidden')
        self.assertEqual(self.job_status(f, job, 'failed', f['tokens'][1])['id'], job)

    def test_39_enqueue_and_dispatch_audit_failures_rollback_all_mail(self):
        f = self.compose_fixture()
        draft, _ = self.save_draft(f, self.draft_args(f, bcc=[{'email': f['addresses'][1]['email']}]))
        args = self.send_args(f, draft)
        self.sql("CREATE FUNCTION engine_test_submission_fault() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN IF NEW.action='submission.accept' THEN RAISE EXCEPTION 'synthetic_submission_fault_marker'; END IF; RETURN NEW; END $$; CREATE TRIGGER engine_test_submission_fault BEFORE INSERT ON engine_audit FOR EACH ROW EXECUTE FUNCTION engine_test_submission_fault();")
        try:
            self.assertEqual(self.send_call(f, args)[0][1]['type'], 'serverFail')
        finally:
            self.sql('DROP TRIGGER engine_test_submission_fault ON engine_audit; DROP FUNCTION engine_test_submission_fault();')
        self.assertEqual(self.sql("SELECT count(*) FROM engine_submissions WHERE account_id='" + f['sender']['id'] + "'"), '0')
        self.assertEqual(self.jmap(f['tokens'][0], 'Email/get', {'accountId': f['sender']['id'], 'ids': [draft['id']]})[1]['list'][0]['mailboxIds'], {f['roles']['drafts']: True})
        self.queue_barrier()
        job, _ = self.submit(f, draft, args)
        before = self.sql("SELECT id,next_uid FROM engine_folders WHERE account_id IN ('" + f['targets'][0]['id'] + "','" + f['targets'][1]['id'] + "') ORDER BY id")
        self.sql("CREATE FUNCTION engine_test_dispatch_fault() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN IF NEW.action='submission.internal.deliver' THEN RAISE EXCEPTION 'synthetic_dispatch_fault_marker'; END IF; RETURN NEW; END $$; CREATE TRIGGER engine_test_dispatch_fault BEFORE INSERT ON engine_audit FOR EACH ROW EXECUTE FUNCTION engine_test_dispatch_fault();")
        try:
            self.release_job(job)
            deadline = time.monotonic() + 5
            while int(self.sql("SELECT attempts FROM engine_submissions WHERE id='" + job + "'")) < 1:
                self.assertLess(time.monotonic(), deadline)
                time.sleep(.1)
            self.assertEqual(self.target_messages(f), [])
            self.assertEqual(self.target_messages(f, 1), [])
            self.assertEqual(self.sql("SELECT id,next_uid FROM engine_folders WHERE account_id IN ('" + f['targets'][0]['id'] + "','" + f['targets'][1]['id'] + "') ORDER BY id"), before)
            self.assertEqual(self.sql("SELECT count(*) FROM engine_submission_deliveries WHERE submission_id='" + job + "'"), '0')
        finally:
            self.sql('DROP TRIGGER engine_test_dispatch_fault ON engine_audit; DROP FUNCTION engine_test_dispatch_fault();')
        self.release_job(job)
        self.job_status(f, job, 'delivered')
        self.assertEqual(len(self.target_messages(f)), 1)
        self.assertEqual(len(self.target_messages(f, 1)), 1)

    def test_40_unavailable_recipient_fails_all_and_explicit_resend_is_distinct(self):
        f = self.compose_fixture()
        self.queue_barrier()
        draft, _ = self.save_draft(f, self.draft_args(f, bcc=[{'email': f['addresses'][1]['email']}]))
        sending = self.send_args(f, draft)
        job, original = self.submit(f, draft, sending)
        target = f['addresses'][1]
        self.put(f['prefix'] + '/addresses/recipient1', {'accountId': target['accountId'], 'email': target['email'], 'active': False})
        self.release_job(job)
        self.assertEqual(self.job_status(f, job, 'failed')['kurrierDelivery']['errorCode'], 'recipientUnavailable')
        self.assertEqual(self.target_messages(f), [])
        self.assertEqual(self.target_messages(f, 1), [])
        self.put(f['prefix'] + '/addresses/recipient1', {'accountId': target['accountId'], 'email': target['email'], 'active': True})
        self.assertEqual(self.send_call(f, sending), original)
        self.assertEqual(self.job_status(f, job, 'failed')['id'], job)
        new_job, _ = self.submit(f, draft)
        self.assertNotEqual(new_job, job)
        self.release_job(new_job)
        self.job_status(f, new_job, 'delivered')
        self.assertEqual(len(self.target_messages(f)), 1)
        self.assertEqual(len(self.target_messages(f, 1)), 1)

    def test_41_uid_capacity_failure_rolls_back_batch_move_draft_and_delivery(self):
        _, _, account, token, _, _, inbox, upload = self.mail_fixture()
        archive = self.jmap(token, 'Mailbox/set', {'accountId': account['id'], 'create': {'archive': {'name': 'Capacity test'}}})[1]['created']['archive']['id']
        self.sql("UPDATE engine_folders SET next_uid=4294967295 WHERE id='" + archive + "'")
        before = self.jmap(token, 'Email/get', {'accountId': account['id'], 'ids': None})[1]
        frontier = self.sql("SELECT id,next_uid FROM engine_folders WHERE account_id='" + account['id'] + "' ORDER BY id")
        batch = {'accountId': account['id'], 'emails': {'a-valid': {'blobId': upload['blobId'], 'mailboxIds': {inbox: True}}, 'z-full': {'blobId': upload['blobId'], 'mailboxIds': {archive: True}}}}
        self.assertEqual(self.jmap(token, 'Email/import', batch)[1]['type'], 'serverFail')
        self.assertEqual(self.jmap(token, 'Email/get', {'accountId': account['id'], 'ids': None})[1], before)
        self.assertEqual(self.sql("SELECT id,next_uid FROM engine_folders WHERE account_id='" + account['id'] + "' ORDER BY id"), frontier)
        message = self.jmap(token, 'Email/import', {'accountId': account['id'], 'emails': {'one': {'blobId': upload['blobId'], 'mailboxIds': {inbox: True}}}})[1]['created']['one']['id']
        before = self.jmap(token, 'Email/get', {'accountId': account['id'], 'ids': [message]})[1]
        move = {'accountId': account['id'], 'update': {message: {'mailboxIds': {archive: True}, 'keywords/$seen': True}}}
        self.assertEqual(self.jmap(token, 'Email/set', move)[1]['type'], 'serverFail')
        self.assertEqual(self.jmap(token, 'Email/get', {'accountId': account['id'], 'ids': [message]})[1], before)
        f = self.compose_fixture()
        draft, saved = self.save_draft(f)
        self.sql("UPDATE engine_folders SET next_uid=4294967295 WHERE id='" + f['roles']['drafts'] + "'")
        replacement = self.draft_args(f)
        replacement.update(kurrierReplaceDraftId=draft['id'], ifInState=saved['newState'])
        before = self.jmap(f['tokens'][0], 'Email/get', {'accountId': f['sender']['id'], 'ids': None})[1]
        self.assertEqual(self.jmap(f['tokens'][0], 'Email/set', replacement)[1]['type'], 'serverFail')
        self.assertEqual(self.jmap(f['tokens'][0], 'Email/get', {'accountId': f['sender']['id'], 'ids': None})[1], before)
        self.sql("UPDATE engine_folders SET next_uid=4294967295 WHERE id='" + f['roles']['sent'] + "'")
        sending = self.send_args(f, draft)
        self.assertEqual(self.send_call(f, sending)[0][1]['type'], 'serverFail')
        self.assertEqual(self.sql("SELECT count(*) FROM engine_submissions WHERE account_id='" + f['sender']['id'] + "'"), '0')
        self.assertEqual(self.jmap(f['tokens'][0], 'Email/get', {'accountId': f['sender']['id'], 'ids': None})[1], before)
        self.sql("UPDATE engine_folders SET next_uid=1 WHERE id='" + f['roles']['sent'] + "'")
        self.queue_barrier()
        job, _ = self.submit(f, draft, sending)
        target_inbox = self.jmap(f['tokens'][1], 'Mailbox/get', {'accountId': f['targets'][0]['id'], 'ids': None})[1]['list']
        target_inbox = next(folder['id'] for folder in target_inbox if folder['role'] == 'inbox')
        self.sql("UPDATE engine_folders SET next_uid=4294967295 WHERE id='" + target_inbox + "'")
        self.release_job(job)
        deadline = time.monotonic() + 5
        while int(self.sql("SELECT attempts FROM engine_submissions WHERE id='" + job + "'")) < 1:
            self.assertLess(time.monotonic(), deadline)
            time.sleep(.1)
        self.assertEqual(self.target_messages(f), [])
        self.assertEqual(self.sql("SELECT count(*) FROM engine_submission_deliveries WHERE submission_id='" + job + "'"), '0')
        self.assertEqual(self.job_status(f, job, 'queued')['undoStatus'], 'pending')
        self.sql("UPDATE engine_folders SET next_uid=1 WHERE id='" + target_inbox + "'")
        self.release_job(job)
        self.job_status(f, job, 'delivered')
        self.assertEqual(len(self.target_messages(f)), 1)

    def test_42_queued_sender_address_rename_rechecks_exact_authority(self):
        f = self.compose_fixture()
        self.queue_barrier()
        draft, _ = self.save_draft(f)
        sending = self.send_args(f, draft)
        job, original = self.submit(f, draft, sending)
        renamed = self.put(f['prefix'] + '/addresses/support', {'accountId': f['sender']['id'], 'email': uuid.uuid4().hex + '@engine.test', 'active': True})
        self.assertEqual(renamed['id'], f['address']['id'])
        self.release_job(job)
        self.assertEqual(self.job_status(f, job, 'failed')['kurrierDelivery']['errorCode'], 'permissionRevoked')
        self.assertEqual(self.target_messages(f), [])
        self.put(f['prefix'] + '/addresses/support', {'accountId': f['sender']['id'], 'email': f['address']['email'], 'active': True})
        self.assertEqual(self.send_call(f, sending), original)
        self.assertEqual(self.job_status(f, job, 'failed')['id'], job)
        self.assertEqual(self.target_messages(f), [])
        other = self.compose_fixture()
        draft, _ = self.save_draft(other)
        job, _ = self.submit(other, draft)
        self.put(other['prefix'] + '/accounts/support', {'displayName': 'Renamed friendly account', 'active': True})
        self.release_job(job)
        self.job_status(other, job, 'delivered')
        self.assertEqual(len(self.target_messages(other)), 1)
