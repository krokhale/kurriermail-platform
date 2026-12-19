"""Mailbox query journeys in the disposable hosted PostgreSQL fixture; no sends."""
import base64
import json
import uuid


class MailboxQueryCases:
    def box_query(self, f, **fields):
        result = self.jmap(f['tokens'][0], 'Mailbox/query', {'accountId': f['sender']['id'], **fields})
        self.assertEqual(result[0], 'Mailbox/query', result)
        return result[1]

    def box_error(self, f, fields, wanted, method='Mailbox/query'):
        result = self.jmap(f['tokens'][0], method, {'accountId': f['sender']['id'], **fields})
        self.assertEqual(result[0], 'error', result)
        self.assertEqual(result[1]['type'], wanted, result)

    def box_forest(self, f):
        result = self.jmap(f['tokens'][0], 'Mailbox/set', {'accountId': f['sender']['id'], 'create': {
            'parentB': {'name': 'B root'}, 'parentA': {'name': 'A root'},
            'childB': {'name': 'A child', 'parentId': '#parentB'},
            'childA': {'name': 'Z child', 'parentId': '#parentA'},
            'leaf': {'name': 'Café_%', 'parentId': '#childB'}}})
        self.assertEqual(result[0], 'Mailbox/set', result)
        self.assertEqual(result[1]['notCreated'], {}, result)
        return {key: value['id'] for key, value in result[1]['created'].items()}

    def test_108_mailbox_query_five_conditions_and_boolean_trees(self):
        f = self.compose_fixture()
        made = self.box_forest(f)
        custom = set(made.values())
        for condition, expected in [
            ({'role': None}, custom),
            ({'hasAnyRole': False}, custom),
            ({'parentId': made['parentB']}, {made['childB']}),
            ({'parentId': made['childB']}, {made['leaf']}),
            ({'name': 'CAFE\u0301_%'}, {made['leaf']}),
            ({'name': "%' OR TRUE --"}, set()),
            ({'isSubscribed': False}, set()),
            ({'role': 'INBOX'}, set()),
            ({'parentId': str(uuid.uuid4())}, set()),
            ({'parentId': made['parentB'].replace('-', '')}, set()),
            ({'operator': 'AND', 'conditions': [{'role': None}, {'name': 'child'}]}, {made['childA'], made['childB']}),
            ({'operator': 'OR', 'conditions': [{'name': 'A root'}, {'name': 'B root'}]}, {made['parentA'], made['parentB']}),
            ({'operator': 'NOT', 'conditions': [{'hasAnyRole': True}]}, custom),
            ({'operator': 'OR', 'conditions': []}, set()),
        ]:
            value = self.box_query(f, filter=condition, calculateTotal=True)
            self.assertEqual(set(value['ids']), expected, condition)
            self.assertEqual(value['total'], len(expected))
        all_ids = self.box_query(f)['ids']
        for op in ['AND', 'NOT']:
            self.assertEqual(self.box_query(f, filter={'operator': op, 'conditions': []})['ids'], all_ids)
        roots = set(self.box_query(f, filter={'parentId': None})['ids'])
        self.assertIn(made['parentA'], roots)
        self.assertNotIn(made['childA'], roots)
        self.assertEqual(self.box_query(f, filter={'role': 'inbox'})['ids'], [f['roles']['inbox']])
        self.assertEqual(self.box_query(f, filter={'hasAnyRole': True, 'role': None})['ids'], [])
        for bad in [{'name': None}, {'name': 1}, {'role': False}, {'isSubscribed': None}, {'parentId': '#creation'}, {'operator': 'AND', 'conditions': [], 'extra': 0}]:
            self.box_error(f, {'filter': bad}, 'invalidArguments')
        self.box_error(f, {'filter': {'unknown': False}}, 'unsupportedFilter')
        deep = {}
        for _ in range(8):
            deep = {'operator': 'NOT', 'conditions': [deep]}
        self.box_error(f, {'filter': deep}, 'invalidArguments')
        self.box_error(f, {'filter': {'operator': 'AND', 'conditions': [{}] * 64}}, 'invalidArguments')

    def test_109_mailbox_query_tree_ranks_independent_filtering_and_corruption(self):
        f = self.compose_fixture()
        made = self.box_forest(f)
        tree = [made[k] for k in ['parentA', 'childA', 'parentB', 'childB', 'leaf']]
        self.assertEqual(self.box_query(f, filter={'role': None}, sortAsTree=True)['ids'], tree)
        self.assertEqual(self.box_query(f, filter={'role': None}, sortAsTree=True, sort=[{'property': 'name', 'isAscending': False}])['ids'], [made[k] for k in ['parentB', 'childB', 'leaf', 'parentA', 'childA']])
        self.assertEqual(self.box_query(f, filter={'name': 'child'}, sortAsTree=True)['ids'], [made['childA'], made['childB']])
        self.assertEqual(self.box_query(f, filter={'name': 'child'}, filterAsTree=True)['ids'], [])
        self.assertEqual(self.box_query(f, filter={'role': None}, sortAsTree=True, filterAsTree=True)['ids'], tree)
        self.assertEqual(self.box_query(f, filter={'name': 'A root'}, filterAsTree=True)['ids'], [made['parentA']])
        account = f['sender']['id']
        self.sql("UPDATE engine_folders SET parent_id='" + made['leaf'] + "' WHERE id='" + made['parentB'] + "';")
        self.box_error(f, {'sortAsTree': True}, 'serverFail')
        self.box_error(f, {'filterAsTree': True, 'filter': {'role': 'inbox'}}, 'serverFail')
        self.assertEqual(len(self.box_query(f, filter={'role': None})['ids']), 5)
        self.sql("UPDATE engine_folders SET parent_id=NULL WHERE id='" + made['parentB'] + "' AND account_id='" + account + "';")

    def test_110_mailbox_query_sort_arguments_and_safe_windows(self):
        f = self.compose_fixture()
        self.box_forest(f)
        all_ids = self.box_query(f)['ids']
        self.assertEqual(self.box_query(f, sort=[])['ids'], all_ids)
        self.assertEqual(self.box_query(f, sort=None)['ids'], all_ids)
        self.assertEqual(self.box_query(f, sort=[{'property': 'sortOrder', 'isAscending': False, 'collation': 'ignored-numeric'}])['ids'], sorted(all_ids))
        self.assertEqual(self.box_query(f, sort=[{'property': 'sortOrder'}, {'property': 'name'}])['ids'], all_ids)
        self.assertEqual(self.box_query(f, position=-2)['ids'], all_ids[-2:])
        self.assertEqual(self.box_query(f, anchor=all_ids[3], anchorOffset=-1, position=100)['ids'], all_ids[2:])
        self.assertEqual(self.box_query(f, position=0, anchorOffset=9007199254740991)['ids'], all_ids)
        self.assertEqual(self.box_query(f, position=9007199254740991)['ids'], [])
        self.assertEqual(self.box_query(f, limit=0)['ids'], [])
        self.assertEqual(self.box_query(f, limit=1)['ids'], all_ids[:1])
        for fields in [{}, {'limit': None}, {'limit': 1001}]:
            self.assertEqual(self.box_query(f, **fields)['limit'], 1000)
        for limit in [0, 1, 1000]:
            self.assertNotIn('limit', self.box_query(f, limit=limit))
        self.assertNotIn('total', self.box_query(f))
        self.assertEqual(self.box_query(f, calculateTotal=True)['total'], len(all_ids))
        self.box_error(f, {'anchor': all_ids[1], 'anchorOffset': 9007199254740991}, 'invalidArguments')
        self.box_error(f, {'anchor': str(uuid.uuid4())}, 'anchorNotFound')
        self.box_error(f, {'anchor': all_ids[1], 'filter': {'isSubscribed': False}}, 'anchorNotFound')
        for field in ['calculateTotal', 'position', 'anchorOffset', 'sortAsTree', 'filterAsTree']:
            self.box_error(f, {field: None}, 'invalidArguments')
        for fields in [{'collapseThreads': False}, {'collapseThreads': None}, {'extra': None}, {'sort': [{'property': 'name', 'keyword': None}]}, {'sort': [{'property': 'sortOrder', 'collation': False}]}, {'anchor': '#x'}, {'accountId': f['sender']['id'].replace('-', '')}]:
            self.box_error(f, fields, 'accountNotFound' if 'accountId' in fields else 'invalidArguments')
        self.box_error(f, {'sort': [{'property': 'name', 'collation': 'i;octet'}]}, 'unsupportedSort')
        self.box_error(f, {'sort': [{'property': 'unknown'}]}, 'unsupportedSort')

    def test_111_mailbox_query_numbers_resync_and_email_default_amendment(self):
        f = self.compose_fixture()
        token, account = f['tokens'][0], f['sender']['id']
        def raw_number(key, literal):
            encoded = json.dumps({'accountId': account})[:-1] + ',"' + key + '":' + literal + '}'
            raw = ('{"using":["urn:ietf:params:jmap:core","urn:kurriermail:params:jmap:mail-preview"],"methodCalls":[["Mailbox/query",' + encoded + ',"number"]]}').encode()
            status, value = self.call('POST', '/jmap', raw=raw, token=token)
            self.assertEqual(status, 200)
            return value['methodResponses'][0]
        for key in ['limit', 'position', 'anchorOffset']:
            expected = None
            for literal in ['1', '1.0', '1e0']:
                result = raw_number(key, literal)
                self.assertEqual(result[0], 'Mailbox/query', result)
                if expected is None:
                    expected = result[1]
                self.assertEqual(result[1], expected)
            self.assertEqual(raw_number(key, '-0.0')[0], 'Mailbox/query')
            for invalid in ['1.5', '9007199254740992', 'true', '"1"']:
                self.assertEqual(raw_number(key, invalid)[1]['type'], 'invalidArguments')
        self.assertEqual(raw_number('limit', '-1')[1]['type'], 'invalidArguments')
        for fields in [{'sinceQueryState': ''}, {'sinceQueryState': 'unknown', 'filter': {'role': None}, 'sort': [{'property': 'sortOrder'}], 'maxChanges': 0, 'upToId': None, 'calculateTotal': True}]:
            self.box_error(f, fields, 'cannotCalculateChanges', 'Mailbox/queryChanges')
        for fields in [{'sinceQueryState': None}, {'sinceQueryState': 'x', 'sortAsTree': False}, {'sinceQueryState': 'x', 'filterAsTree': None}, {'sinceQueryState': 'x', 'position': 0}, {'sinceQueryState': 'x', 'maxChanges': -1}, {'sinceQueryState': 'x', 'upToId': '#x'}]:
            self.box_error(f, fields, 'invalidArguments', 'Mailbox/queryChanges')
        self.box_error(f, {'sinceQueryState': 'x', 'filter': {'text': 'unsupported'}}, 'unsupportedFilter', 'Mailbox/queryChanges')
        email = self.jmap(token, 'Email/query', {'accountId': account})
        self.assertEqual(email[0], 'Email/query')
        # Frozen Email/query amendment: raw omission now equals null (1000).
        # The SDK retains typed omission by sending explicit 50 separately.
        self.assertEqual(email[1]['limit'], 1000)
        self.assertEqual(self.jmap(token, 'Email/query', {'accountId': account, 'sortAsTree': False})[1]['type'], 'invalidArguments')

    def test_112_mailbox_query_pages_state_current_grants_and_reference_partitions(self):
        f = self.compose_fixture()
        account, token = f['sender']['id'], f['tokens'][0]
        session = self.call('GET', '/jmap/session', token=token)[1]
        preview = session['capabilities']['urn:kurriermail:params:jmap:mail-preview']
        self.assertTrue(preview['features']['mailboxQuery'])
        self.assertEqual(preview['maxMailboxQueryCandidates'], 10000)
        self.assertEqual(preview['maxMailboxQueryLimit'], 1000)
        self.assertEqual(preview['maxMailboxQuerySourceBytes'], 8388608)
        self.assertEqual(preview['maxMailboxQueryWorkBytes'], 67108864)
        before = self.jmap(token, 'Mailbox/get', {'accountId': account})[1]
        email_before = self.jmap(token, 'Email/get', {'accountId': account, 'ids': []})[1]
        query = self.box_query(f)
        self.assertIn('query-v3-Mailbox', base64.urlsafe_b64decode(query['queryState'] + '===').decode())
        self.assertEqual(query, self.box_query(f))
        self.sql("INSERT INTO engine_folders(id,account_id,name,uid_validity) SELECT gen_random_uuid(),'" + account + "','page-'||n,1 FROM generate_series(1,101) n;")
        selected = self.box_query(f, filter={'name': 'page-'}, calculateTotal=True, limit=50)
        self.assertEqual(selected['total'], 101)
        self.assertEqual(len(selected['ids']), 50)
        self.assertEqual(len(self.box_query(f, filter={'name': 'page-'}, position=100, limit=50)['ids']), 1)
        batch = self.batch(token, [
            ['Mailbox/query', {'accountId': account, 'filter': {'name': 'page-'}, 'limit': 50}, 'query'],
            ['Mailbox/get', {'accountId': account, '#ids': {'resultOf': 'query', 'name': 'Mailbox/query', 'path': '/ids'}}, 'get']])
        self.assertEqual([r[0] for r in batch], ['Mailbox/query', 'Mailbox/get'])
        self.assertEqual([r['id'] for r in batch[1][1]['list']], batch[0][1]['ids'])
        self.assertEqual(batch[1][1]['notFound'], [])
        self.assertEqual(self.jmap(token, 'Email/get', {'accountId': account, 'ids': []})[1], email_before)
        self.assertEqual(self.jmap(token, 'Mailbox/get', {'accountId': account, 'ids': [r['id'] for r in before['list']]})[1]['state'], before['state'])
        created = self.jmap(token, 'Mailbox/set', {'accountId': account, 'create': {'new': {'name': 'guarded-new'}}})[1]['created']['new']['id']
        self.assertNotEqual(self.box_query(f)['queryState'], query['queryState'])
        result = self.batch(token, [['Mailbox/query', {'accountId': account, 'filter': {'name': 'guarded-new'}}, 'query'], ['Mailbox/set', {'accountId': account, 'destroy': [created]}, 'delete'], ['Mailbox/get', {'accountId': account, '#ids': {'resultOf': 'query', 'name': 'Mailbox/query', 'path': '/ids'}}, 'get']])
        self.assertEqual(result[-1][1]['list'], [])
        self.assertEqual(result[-1][1]['notFound'], [created])
        person = f['people'][0]['id']
        self.put(f['prefix'] + '/accounts/' + account + '/grants/' + person, {'read': True, 'modify': False, 'sendAsAddressIds': []})
        self.assertEqual(self.box_query(f, filter={'isSubscribed': True})['accountId'], account)
        self.put(f['prefix'] + '/accounts/' + account + '/grants/' + person, {'read': False, 'modify': False, 'sendAsAddressIds': []})
        self.box_error(f, {}, 'accountNotFound')
        self.box_error(f, {'sinceQueryState': 'x'}, 'accountNotFound', 'Mailbox/queryChanges')
