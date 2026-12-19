"""Import request/item/source/date contract in run-owned PostgreSQL fixtures."""
import base64
import json
import uuid


class ImportCases:
    def import_blob(self, f, raw):
        code, value = self.call('POST', '/jmap/upload/' + f['sender']['id'], raw=raw, token=f['tokens'][0], extra_headers={'Content-Type': 'message/rfc822'})
        self.assertEqual(code, 201)
        return value['blobId']

    def import_call(self, f, emails, **extra):
        result = self.jmap(f['tokens'][0], 'Email/import', {'accountId': f['sender']['id'], 'emails': emails, **extra})
        self.assertEqual(result[0], 'Email/import', result)
        return result[1]

    def test_118_import_item_errors_are_partial_finite_and_sources_stay_private(self):
        f = self.compose_fixture()
        account, inbox, token = f['sender']['id'], f['roles']['inbox'], f['tokens'][0]
        raw = 'From: André <source@example.invalid>\r\nSubject: 原文 café\r\n\r\nExact UTF-8 bytes.\r\n'.encode()
        blob = self.import_blob(f, raw)
        item = {'blobId': blob, 'mailboxIds': {inbox: True}}
        foreign = self.compose_fixture()
        foreign_blob = self.import_blob(foreign, b'Subject: Private\r\n\r\nForeign')
        malformed = b'Subject: ' + b'x' * 70000 + b'\r\n\r\nUnchanged malformed upload'
        malformed_blob = self.import_blob(f, malformed)
        cases = {'badMIME': {**item, 'blobId': malformed_blob}, 'okay': item, 'badValue': False, 'missing': {}, 'badFields': {'blobId': None, 'mailboxIds': [], 'keywords': None, 'receivedAt': None}, 'unknown': {**item, 'private field name': True}, 'unavailable': {**item, 'blobId': 'u_' + str(uuid.uuid4())}, 'foreignBlob': {**item, 'blobId': foreign_blob}, 'badFolder': {**item, 'mailboxIds': {str(uuid.uuid4()): True}}, 'foreignFolder': {**item, 'mailboxIds': {foreign['roles']['inbox']: True}}, 'badKeyword': {**item, 'keywords': {'not an atom': True}}, 'nullKeyword': {**item, 'keywords': None}, 'badDate': {**item, 'receivedAt': None}}
        result = self.import_call(f, cases)
        self.assertEqual(set(result['created']), {'okay'})
        self.assertEqual(set(result['notCreated']), set(cases) - {'okay'})
        for key, error in result['notCreated'].items():
            self.assertEqual(error['type'], 'invalidEmail' if key == 'badMIME' else 'invalidProperties')
            self.assertNotIn('description', error)
            self.assertTrue(set(error.get('properties', [])) <= {'blobId', 'mailboxIds', 'keywords', 'receivedAt'})
        self.assertEqual(result['notCreated']['badFields']['properties'], ['blobId', 'mailboxIds', 'keywords', 'receivedAt'])
        self.assertEqual(self.raw_download(token, account, malformed_blob), (200, malformed))
        first = result['created']['okay']
        self.assertEqual(self.raw_download(token, account, first['blobId']), (200, raw))
        # A source shared by hash remains private to the actor that uploaded it.
        peer = self.token('delegation', {'sub': f['people'][1]['authSubject'], 'tenantId': f['tenant']['id']})
        code, private = self.call('POST', '/jmap/upload/' + account, raw=raw, token=peer, extra_headers={'Content-Type': 'message/rfc822'})
        self.assertEqual(code, 201)
        result = self.import_call(f, {'private': {**item, 'blobId': private['blobId']}, 'existingEmailBlob': {**item, 'blobId': first['blobId']}, 'fine': item})
        self.assertEqual(set(result['created']), {'fine'})
        self.assertEqual(set(result['notCreated']), {'private', 'existingEmailBlob'})
        self.assertNotEqual(result['created']['fine']['id'], first['id'])

    def test_119_import_method_shape_count_defaults_guard_and_noop_states(self):
        f = self.compose_fixture()
        token, account = f['tokens'][0], f['sender']['id']
        empty = self.import_call(f, {}, ifInState=None)
        self.assertEqual(empty['oldState'], empty['newState'])
        self.assertIsNone(empty['created']); self.assertIsNone(empty['notCreated'])
        invalid = self.import_call(f, {'bad': None, 'other': {'blobId': 'unknown'}})
        self.assertIsNone(invalid['created'])
        self.assertEqual(invalid['oldState'], empty['newState'])
        self.assertEqual(invalid['newState'], empty['newState'])
        requests = [({'emails': None}, 'invalidArguments'), ({'emails': {'bad key': {}}}, 'invalidArguments'), ({'emails': {}, 'extra': None}, 'invalidArguments'), ({'emails': {}, 'ifInState': True}, 'invalidArguments'), ({'emails': {}, 'ifInState': 'é' * 1025}, 'invalidArguments'), ({'emails': {}, 'ifInState': ''}, 'stateMismatch'), ({'emails': {str(n): None for n in range(101)}}, 'requestTooLarge')]
        for fields, code in requests:
            result = self.jmap(token, 'Email/import', {'accountId': account, **fields})
            self.assertEqual(result[0], 'error', result); self.assertEqual(result[1]['type'], code, result)
        result = self.jmap(token, 'Email/import', {'accountId': account.replace('-', ''), 'emails': {}})
        self.assertEqual(result[1]['type'], 'accountNotFound')
        raw = b'Subject: Guard\r\n\r\nBody'
        blob = self.import_blob(f, raw)
        first = self.import_call(f, {'first': {'blobId': blob, 'mailboxIds': {f['roles']['inbox']: True}}})
        stale = self.jmap(token, 'Email/import', {'accountId': account, 'ifInState': empty['newState'], 'emails': {'no': {'blobId': blob, 'mailboxIds': {f['roles']['inbox']: True}}}})
        self.assertEqual(stale[1]['type'], 'stateMismatch')
        # Preserve the existing guard decoder; do not apply /changes canonicalization.
        decoded = base64.urlsafe_b64decode(first['newState'] + '===').decode()
        prefix, counter = decoded.rsplit(':', 1)
        alias = base64.urlsafe_b64encode((prefix + ':+' + counter).encode()).rstrip(b'=').decode()
        next = self.import_call(f, {'next': {'blobId': blob, 'mailboxIds': {f['roles']['inbox']: True}}}, ifInState=alias)
        self.assertEqual(next['oldState'], first['newState'])
        self.assertNotEqual(next['oldState'], alias)
        self.assertNotEqual(next['newState'], first['newState'])

        # Valid bounded MIME with repeated tree work exhausts the shared work
        # budget; even a good neighbor cannot be committed before preparation.
        nested = b'Content-Type: text/plain\r\n\r\n' + b'A' * (4 * 1024 * 1024)
        for n in range(13):
            boundary = ('budget' + str(n)).encode()
            nested = b'Content-Type: multipart/mixed; boundary=' + boundary + b'\r\n\r\n--' + boundary + b'\r\n' + nested + b'\r\n--' + boundary + b'--\r\n'
        expensive = self.import_blob(f, nested)
        overflow = self.jmap(token, 'Email/import', {'accountId': account, 'emails': {'work': {'blobId': expensive, 'mailboxIds': {f['roles']['inbox']: True}}, 'neighbor': {'blobId': blob, 'mailboxIds': {f['roles']['inbox']: True}}}})
        self.assertEqual(overflow[0], 'error'); self.assertEqual(overflow[1]['type'], 'tooLarge')
        self.assertEqual(self.change_state(f, 'Email'), next['newState'])

    def test_120_import_date_defaults_received_comments_and_lossless_original_fraction(self):
        f = self.compose_fixture()
        raw = b'Received: malformed\r\nReceived: from "trace; token" (outer (nested; note)) by local;\r\n Tue, 02 Jan 2024 03:04:05 +0200 (after; delimiter)\r\nReceived: from later; Thu, 02 Jan 2025 03:04:05 +0200\r\nSubject: Date defaults\r\n\r\nBody'
        blob = self.import_blob(f, raw)
        item = {'blobId': blob, 'mailboxIds': {f['roles']['inbox']: True}}
        accepted = ['0000-01-01T00:00:00Z', '9999-12-31T23:59:59.999999Z', '1970-01-01T00:00:00.000001+00:30', '2000-01-01T01:00:00.1234560000000000+01:00', '2000-01-01t00:00:00z', '2000-1-1 0:0:0UTC', '1-01-01T00:00:00Z']
        rejected = ['+002000-01-01T00:00:00Z', '+000000-01-01T00:00:00Z', '2000-01-01T00:00:00.1234560001Z', '2000-01-01T00:00:00.0000000001Z', '2016-12-31T23:59:60Z', '0000-01-01T00:00:00+00:01', '9999-12-31T23:59:59-00:01']
        values = {'default': item, **{'a' + str(n): {**item, 'receivedAt': date} for n, date in enumerate(accepted)}, **{'r' + str(n): {**item, 'receivedAt': date} for n, date in enumerate(rejected)}}
        result = self.import_call(f, values)
        self.assertEqual(set(result['created']), {'default'} | {'a' + str(n) for n in range(len(accepted))})
        self.assertEqual(set(result['notCreated']), {'r' + str(n) for n in range(len(rejected))})
        for error in result['notCreated'].values(): self.assertEqual(error, {'type': 'invalidProperties', 'properties': ['receivedAt']})
        ids = [result['created'][key]['id'] for key in result['created']]
        rows = self.jmap(f['tokens'][0], 'Email/get', {'accountId': f['sender']['id'], 'ids': ids, 'properties': ['id', 'receivedAt']})[1]['list']
        dates = {row['id']: row['receivedAt'] for row in rows}
        expected = ['0000-01-01T00:00:00Z', '9999-12-31T23:59:59.999999Z', '1969-12-31T23:30:00.000001Z', '2000-01-01T00:00:00.123456Z', '2000-01-01T00:00:00Z', '2000-01-01T00:00:00Z', '0001-01-01T00:00:00Z']
        self.assertEqual(dates[result['created']['default']['id']], '2024-01-02T01:04:05Z')
        for n, value in enumerate(expected): self.assertEqual(dates[result['created']['a' + str(n)]['id']], value)
        # No representable trace means one transaction clock for fallback items.
        blob = self.import_blob(f, b'Received: from mx; Sat, 31 Dec 2016 23:59:60 +0000\r\n\r\nFallback')
        item = {'blobId': blob, 'mailboxIds': {f['roles']['inbox']: True}}
        fallback = self.import_call(f, {'one': item, 'two': item})
        rows = self.jmap(f['tokens'][0], 'Email/get', {'accountId': f['sender']['id'], 'ids': [v['id'] for v in fallback['created'].values()], 'properties': ['receivedAt']})[1]['list']
        self.assertEqual(rows[0]['receivedAt'], rows[1]['receivedAt'])

    def test_121_import_creation_references_fail_only_the_bad_item(self):
        f = self.compose_fixture()
        blob = self.import_blob(f, b'Subject: References\r\n\r\nExact')
        folder = f['roles']['inbox']
        item = {'blobId': blob, 'mailboxIds': {'#folder': True}}
        code, result = self.call('POST', '/jmap', {'using': ['urn:ietf:params:jmap:core', 'urn:kurriermail:params:jmap:mail-preview'], 'createdIds': {'folder': folder}, 'methodCalls': [['Email/import', {'accountId': f['sender']['id'], 'emails': {'valid': item, 'collision': {**item, 'mailboxIds': {'#folder': True, folder: True}}, 'unresolved': {**item, 'mailboxIds': {'#missing': True}}}}, 'import'], ['Email/prepareReply', {'accountId': f['sender']['id'], '#emailId': {'resultOf': 'import', 'name': 'Email/import', 'path': '/created/valid/id'}}, 'read']]}, token=f['tokens'][0])
        self.assertEqual(code, 200)
        imported, fetched = result['methodResponses']
        self.assertEqual(imported[0], 'Email/import'); self.assertEqual(fetched[0], 'Email/prepareReply')
        self.assertEqual(set(imported[1]['created']), {'valid'})
        for error in imported[1]['notCreated'].values(): self.assertEqual(error, {'type': 'invalidProperties', 'properties': ['mailboxIds']})
        self.assertEqual(fetched[1]['emailId'], imported[1]['created']['valid']['id'])
        metadata = self.jmap(f['tokens'][0], 'Email/get', {'accountId': f['sender']['id'], 'ids': [fetched[1]['emailId']], 'properties': ['mailboxIds']})[1]
        self.assertEqual(metadata['list'][0]['mailboxIds'], {folder: True})
        self.assertEqual(result['createdIds']['valid'], imported[1]['created']['valid']['id'])

    def test_122_import_duplicates_raw_recovery_and_current_modify(self):
        f = self.compose_fixture()
        raw = b'Subject: Recover unreadable\r\nMessage-ID: <independent@example.invalid>\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\n=GG'
        blob = self.import_blob(f, raw)
        item = {'blobId': blob, 'mailboxIds': {f['roles']['inbox']: True}}
        result = self.import_call(f, {'a': item, 'b': item})
        a, b = result['created']['a'], result['created']['b']
        self.assertNotEqual(a['id'], b['id']); self.assertNotEqual(a['blobId'], b['blobId'])
        self.assertEqual(self.raw_download(f['tokens'][0], f['sender']['id'], a['blobId']), (200, raw))
        bad = self.jmap(f['tokens'][0], 'Email/get', {'accountId': f['sender']['id'], 'ids': [a['id']]})
        self.assertEqual(bad[1]['type'], 'invalidData')
        headers = self.jmap(f['tokens'][0], 'Email/get', {'accountId': f['sender']['id'], 'ids': [a['id']], 'properties': ['header:Subject:asText']})
        self.assertEqual(headers[1]['list'][0]['header:Subject:asText'], 'Recover unreadable')
        self.jmap(f['tokens'][0], 'Email/set', {'accountId': f['sender']['id'], 'update': {a['id']: {'keywords/$flagged': True}}})
        rows = self.jmap(f['tokens'][0], 'Email/get', {'accountId': f['sender']['id'], 'ids': [a['id'], b['id']], 'properties': ['id', 'keywords']})[1]['list']
        self.assertEqual(next(v for v in rows if v['id'] == b['id'])['keywords'], {})
        self.put(f['prefix'] + '/accounts/' + f['sender']['id'] + '/grants/' + f['people'][0]['id'], {'read': True, 'modify': False, 'sendAsAddressIds': []})
        before = self.change_state(f, 'Email')
        denied = self.jmap(f['tokens'][0], 'Email/import', {'accountId': f['sender']['id'], 'ifInState': 'invalid', 'emails': {'x': item}})
        self.assertEqual(denied[0], 'error'); self.assertEqual(denied[1]['type'], 'forbidden')
        self.assertEqual(before, self.change_state(f, 'Email'))
