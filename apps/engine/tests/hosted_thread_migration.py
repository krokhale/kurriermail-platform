"""Upgrade an old hosted binary's synthetic mail without regrouping published IDs."""
import argparse
import json
import os
import pathlib
import shutil
import subprocess
import time
import uuid

import hosted


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', required=True, help='Prior reviewed hosted binary')
    parser.add_argument('--new-binary', required=True)
    parser.add_argument('--database-url-file', required=True)
    parser.add_argument('--container', default='kurriermail-engine-dev-pg')
    parser.add_argument('--docker', default=shutil.which('docker'))
    parser.add_argument('--openssl', default=shutil.which('openssl'))
    config = parser.parse_args()
    assert config.container.startswith('kurriermail-engine-dev-')
    config.cert = config.key = config.ca = None
    hosted.CONFIG = config
    cls = hosted.Hosted
    try:
        cls.setUpClass()
        case = cls('runTest')
        f = case.compose_fixture()
        mid = uuid.uuid4().hex+'@x'
        first = case.thread_import(f, mid, receivedAt='2027-01-01T00:00:00Z')
        second = case.thread_import(f, mid, receivedAt='2027-01-02T00:00:00Z')
        assert first['threadId'] != second['threadId'], 'Input is not old singleton behavior'
        account=f['sender']['id']; token=f['tokens'][0]
        manifest_sql="SELECT coalesce(jsonb_agg(to_jsonb(e) ORDER BY id),'[]') FROM engine_emails e WHERE account_id='"+account+"'"
        before = cls.sql(manifest_sql)
        session_before=case.call('GET','/jmap/session',token=token)[1]['state']
        raw_before = case.raw_download(token, account, first['blobId'])
        old = cls.processes[0]; old.terminate(); old.wait(timeout=10)
        log=(cls.root/'server-a-migration.log').open('wb'); cls.logs.append(log)
        cls.processes[0]=subprocess.Popen([config.new_binary, 'serve-hosted'], env=cls.environments[0],
                                         stdin=subprocess.DEVNULL, stdout=log, stderr=log)
        deadline=time.monotonic()+20
        while True:
            assert cls.processes[0].poll() is None, 'Upgraded owned process exited'
            try:
                if case.call('GET', '/health')[0] == 200:
                    break
            except OSError:
                pass
            assert time.monotonic()<deadline, 'Upgrade health deadline'
            time.sleep(.05)
        assert cls.sql(manifest_sql) == before, 'Migration changed published mail'
        assert case.call('GET','/jmap/session',token=token)[1]['state'] != session_before, 'Discovery state failed to reflect upgraded capabilities'
        assert case.raw_download(token, account, first['blobId']) == raw_before
        current=case.thread_get(f, [first['threadId'], second['threadId']])
        assert len(current['list']) == 2
        child=case.thread_import(f, uuid.uuid4().hex+'@x', [mid], subject='Re: Conversation')
        assert child['threadId'] == first['threadId'], 'Deterministic oldest own-ID mapping not used'
        assert case.thread_get(f, [second['threadId']])['list'][0]['emailIds'] == [second['id']]
        print(json.dumps({'upgrade':'pass','publishedIdsPreserved':True,'rawBytesPreserved':True,
                          'existingSingletonsNotRegrouped':True,'newReplyUsesSeededKey':True,
                          'sessionStateReflectsCapabilityUpgrade':True}))
    finally:
        cls.doClassCleanups()


if __name__ == '__main__':
    main()
