"""Authenticated cross-account copy, partial results and durable request replay."""
import concurrent.futures
import copy
import uuid

BAD = b'Subject: Synthetic copy without decode\r\nMessage-ID: <copy@example.invalid>\r\nContent-Type: text/plain\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\n=GG'

class CopyCases:
    def copy_fixture(self, raw=BAD):
        tenant,people,source,tokens,inbox,email=self.mime_fixture(raw)
        prefix='/v1/tenants/'+tenant['id']
        target=self.put(prefix+'/accounts/copy-target',{'displayName':'Copy target','active':True})
        for person in people[:2]:self.put(prefix+'/accounts/'+target['id']+'/grants/'+person['id'],{'read':True,'modify':True,'sendAsAddressIds':[]})
        folder=next(f['id'] for f in self.jmap(tokens[0],'Mailbox/get',{'accountId':target['id']})[1]['list'] if f['role']=='inbox')
        args={'fromAccountId':source['id'],'accountId':target['id'],'kurrierClientMutationId':str(uuid.uuid4()),'create':{'notTheOriginalId':{'id':email['id'],'mailboxIds':{folder:True}}}}
        return tenant,people,source,tokens,email,target,folder,args
    def copy_batch(self,token,args,tail=None):
        status,body=self.call('POST','/jmap',{'using':['urn:ietf:params:jmap:core','urn:kurriermail:params:jmap:mail-preview'],'methodCalls':[['Email/copy',args,'copy'],*(tail or [])],'createdIds':{}},token=token)
        self.assertEqual(status,200);return body
    def test_73_copy_malformed_raw_metadata_overrides_and_partial_results(self):
        _,_,source,tokens,email,target,folder,args=self.copy_fixture()
        source_meta=self.jmap(tokens[0],'Email/get',{'accountId':source['id'],'ids':[email['id']],'properties':['id','keywords','receivedAt','threadId']})[1]['list'][0]
        args['create']['missing']={'id':str(uuid.uuid4()),'mailboxIds':{folder:True}}
        args['create']['unsupported']={'id':email['id'],'mailboxIds':{folder:True},'subject':'Cannot change raw MIME'}
        args['create']['foreignFolder']={'id':email['id'],'mailboxIds':{str(uuid.uuid4()):True}}
        result=self.jmap(tokens[0],'Email/copy',args);self.assertEqual(result[0],'Email/copy');result=result[1]
        self.assertEqual(result['notCreated']['missing'],{'type':'notFound'});self.assertEqual(result['notCreated']['unsupported'],{'type':'invalidProperties','properties':['subject']});self.assertEqual(result['notCreated']['foreignFolder']['type'],'invalidProperties')
        new=result['created']['notTheOriginalId'];self.assertNotEqual(new['id'],email['id']);self.assertNotEqual(new['threadId'],source_meta['threadId']);self.assertEqual(self.raw_download(tokens[0],target['id'],new['blobId']),(200,BAD))
        metadata=self.jmap(tokens[0],'Email/get',{'accountId':target['id'],'ids':[new['id']],'properties':['keywords','receivedAt']})[1]['list'][0];self.assertEqual(metadata['keywords'],source_meta['keywords']);self.assertEqual(metadata['receivedAt'],source_meta['receivedAt'])
        self.assertEqual(self.jmap(tokens[0],'Email/get',{'accountId':target['id'],'ids':[new['id']],'properties':['bodyStructure']})[1]['type'],'invalidData')
        fresh=copy.deepcopy(args);fresh['kurrierClientMutationId']=str(uuid.uuid4());fresh['create']={'override':{'id':email['id'],'mailboxIds':{folder:True},'keywords':{'$flagged':True},'receivedAt':'2019-01-02T03:04:05.123456Z'}}
        other=self.jmap(tokens[0],'Email/copy',fresh)[1]['created']['override'];self.assertNotEqual(other['id'],new['id']);self.assertEqual(other['threadId'],new['threadId'])
        metadata=self.jmap(tokens[0],'Email/get',{'accountId':target['id'],'ids':[other['id']],'properties':['keywords','receivedAt']})[1]['list'][0];self.assertEqual(metadata,{'id':other['id'],'keywords':{'$flagged':True},'receivedAt':'2019-01-02T03:04:05.123456Z'})
    def test_74_copy_creation_references_separate_cleanup_and_zero_noop(self):
        _,_,source,tokens,email,target,folder,args=self.copy_fixture()
        args['create']['notTheOriginalId']['id']='#original';args['create']['notTheOriginalId']['mailboxIds']={'#destination':True};args['onSuccessDestroyOriginal']=True;args['destroyFromIfInState']='stale'
        calls=[['Mailbox/set',{'accountId':target['id'],'create':{'destination':{'name':'Copied'}}},'folder'],['Email/copy',args,'copy'],['Email/prepareReply',{'accountId':target['id'],'#emailId':{'resultOf':'copy','name':'Email/copy','path':'/created/notTheOriginalId/id'}},'reply']]
        status,body=self.call('POST','/jmap',{'using':['urn:ietf:params:jmap:core','urn:kurriermail:params:jmap:mail-preview'],'methodCalls':calls,'createdIds':{'original':email['id']}},token=tokens[0]);self.assertEqual(status,200)
        responses=body['methodResponses'];self.assertEqual([r[0] for r in responses],['Mailbox/set','Email/copy','error','Email/prepareReply']);self.assertEqual(responses[1][2],responses[2][2]);self.assertEqual(responses[2][1],{'type':'stateMismatch'})
        new=body['createdIds']['notTheOriginalId'];self.assertEqual(responses[3][1]['emailId'],new);self.assertEqual(self.jmap(tokens[0],'Email/get',{'accountId':target['id'],'ids':[new],'properties':['mailboxIds']})[1]['list'],[{'id':new,'mailboxIds':{body['createdIds']['destination']:True}}]);self.assertEqual(self.jmap(tokens[0],'Email/get',{'accountId':source['id'],'ids':[email['id']],'properties':['id']})[1]['notFound'],[])
        empty=copy.deepcopy(args);empty['kurrierClientMutationId']=str(uuid.uuid4());empty['create']={'missing':{'id':str(uuid.uuid4()),'mailboxIds':{folder:True}}}
        empty=self.copy_batch(tokens[0],empty)['methodResponses'];self.assertEqual(len(empty),1);self.assertIsNone(empty[0][1]['created']);self.assertEqual(empty[0][1]['oldState'],empty[0][1]['newState'])
        _,_,source,tokens,email,target,folder,args=self.copy_fixture();args['onSuccessDestroyOriginal']=True;args['create']['anotherCreationKey']=copy.deepcopy(args['create']['notTheOriginalId'])
        moved=self.copy_batch(tokens[0],args)['methodResponses'];self.assertEqual([r[0] for r in moved],['Email/copy','Email/set']);self.assertEqual(moved[1][1]['destroyed'],[email['id']]);self.assertEqual(len(moved[0][1]['created']),2);self.assertEqual(moved[0][2],moved[1][2])
    def test_75_copy_current_grants_read_only_source_and_terminal_cleanup(self):
        tenant,people,source,tokens,email,target,folder,args=self.copy_fixture();prefix='/v1/tenants/'+tenant['id'];path=prefix+'/accounts/'+source['id']+'/grants/'+people[1]['id']
        self.put(path,{'read':True,'modify':False,'sendAsAddressIds':[]})
        args['onSuccessDestroyOriginal']=True
        result=self.copy_batch(tokens[1],args)['methodResponses'];self.assertEqual([r[0] for r in result],['Email/copy','error']);self.assertEqual(result[1][1],{'type':'forbidden'});self.assertEqual(len(result[0][1]['created']),1)
        self.put(path,{'read':False,'modify':False,'sendAsAddressIds':[]});self.assertEqual(self.jmap(tokens[1],'Email/copy',args)[1]['type'],'fromAccountNotFound')
        self.put(path,{'read':True,'modify':True,'sendAsAddressIds':[]});self.assertEqual(self.copy_batch(tokens[1],args)['methodResponses'],result);self.assertEqual(self.jmap(tokens[1],'Email/get',{'accountId':source['id'],'ids':[email['id']],'properties':['id']})[1]['notFound'],[])
        target_path=prefix+'/accounts/'+target['id']+'/grants/'+people[1]['id'];self.put(target_path,{'read':True,'modify':False,'sendAsAddressIds':[]});self.assertEqual(self.jmap(tokens[1],'Email/copy',args)[1]['type'],'forbidden')
        self.assertEqual(self.jmap(tokens[2],'Email/copy',args)[1]['type'],'accountNotFound')
    def test_76_copy_state_guards_same_account_and_validation(self):
        _,_,source,tokens,email,target,folder,args=self.copy_fixture(raw=b'\r\nHeaderless copy body')
        for changes in [{'ifFromInState':'stale'},{'ifInState':'stale'}]:self.assertEqual(self.jmap(tokens[0],'Email/copy',dict(args,**changes))[1]['type'],'stateMismatch')
        self.assertEqual(self.jmap(tokens[0],'Email/copy',dict(args,accountId=source['id']))[1]['type'],'invalidArguments');self.assertEqual(self.jmap(tokens[0],'Email/copy',dict(args,accountId=target['id'].replace('-','')))[1]['type'],'invalidArguments')
        too_many=dict(args,create={str(i):args['create']['notTheOriginalId'] for i in range(101)});self.assertEqual(self.jmap(tokens[0],'Email/copy',too_many)[1]['type'],'invalidArguments')
        args['create']={
            'missingMailbox':{'id':email['id']},'falseMailbox':{'id':email['id'],'mailboxIds':{folder:False}},
            'badKeywords':{'id':email['id'],'mailboxIds':{folder:True},'keywords':{'$seen':False}},
            'badDate':{'id':email['id'],'mailboxIds':{folder:True},'receivedAt':'2020-01-01T00:00:00+00:00'},'fineDate':{'id':email['id'],'mailboxIds':{folder:True},'receivedAt':'2020-01-01T00:00:00.123456789Z'},'zeroFraction':{'id':email['id'],'mailboxIds':{folder:True},'receivedAt':'2020-01-01T00:00:00.000Z'},
            'noncanonicalEmail':{'id':email['id'].replace('-',''),'mailboxIds':{folder:True}},'noncanonicalFolder':{'id':email['id'],'mailboxIds':{folder.replace('-',''):True}},'valid':{'id':email['id'],'mailboxIds':{folder:True}}}
        result=self.jmap(tokens[0],'Email/copy',args)[1];self.assertEqual(set(result['created']),{'valid'});self.assertEqual(set(result['notCreated']),{'missingMailbox','falseMailbox','badKeywords','badDate','fineDate','zeroFraction','noncanonicalEmail','noncanonicalFolder'});self.assertEqual(self.raw_download(tokens[0],target['id'],result['created']['valid']['blobId']),(200,b'\r\nHeaderless copy body'))
    def test_77_copy_concurrent_intent_and_exact_replay_after_delete(self):
        _,_,source,tokens,email,target,folder,args=self.copy_fixture();args['onSuccessDestroyOriginal']=True
        with concurrent.futures.ThreadPoolExecutor(max_workers=8) as pool:results=list(pool.map(lambda _:self.copy_batch(tokens[0],args),range(8)))
        self.assertTrue(all(r==results[0] for r in results));result=results[0]['methodResponses'];self.assertEqual(result[1][1]['destroyed'],[email['id']]);new=result[0][1]['created']['notTheOriginalId']
        self.assertEqual(self.jmap(tokens[0],'Email/query',{'accountId':target['id'],'calculateTotal':True})[1]['total'],1)
        changed=copy.deepcopy(args);changed['create']['notTheOriginalId']['keywords']={};self.assertEqual(self.jmap(tokens[0],'Email/copy',changed)[1]['type'],'idempotencyConflict')
        self.restart_hosted('copy');self.assertEqual(self.copy_batch(tokens[0],args),results[0]);self.assertEqual(self.raw_download(tokens[0],target['id'],new['blobId']),(200,BAD))
    def test_78_copy_actor_scope_raw_standard_guards_and_empty_intent(self):
        _,_,source,tokens,email,target,folder,args=self.copy_fixture()
        first=self.jmap(tokens[0],'Email/copy',args)[1];second=self.jmap(tokens[1],'Email/copy',args)[1]
        self.assertNotEqual(first['created']['notTheOriginalId']['id'],second['created']['notTheOriginalId']['id'])
        self.assertEqual(self.jmap(tokens[0],'Email/copy',args)[1],first);self.assertEqual(self.jmap(tokens[1],'Email/copy',args)[1],second)
        bare=copy.deepcopy(args);bare.pop('kurrierClientMutationId');bare['ifInState']=self.jmap(tokens[0],'Email/get',{'accountId':target['id'],'ids':[],'properties':['id']})[1]['state']
        self.assertEqual(self.jmap(tokens[0],'Email/copy',bare)[0],'Email/copy');self.assertEqual(self.jmap(tokens[0],'Email/copy',bare)[1]['type'],'stateMismatch')
        foreign=dict(args,fromAccountId=str(uuid.uuid4()),kurrierClientMutationId=str(uuid.uuid4()));self.assertEqual(self.jmap(tokens[0],'Email/copy',foreign)[1]['type'],'fromAccountNotFound')
        empty=dict(args,create={},onSuccessDestroyOriginal=True,kurrierClientMutationId=str(uuid.uuid4()));result=self.copy_batch(tokens[0],empty)['methodResponses'];self.assertEqual(len(result),1);self.assertIsNone(result[0][1]['created']);self.assertIsNone(result[0][1]['notCreated']);self.assertEqual(result[0][1]['oldState'],result[0][1]['newState'])
    def test_123_copy_original_fraction_precision_preserves_partial_results_and_replay(self):
        _,_,source,tokens,email,target,folder,args=self.copy_fixture()
        valid={
            'whole':('2020-01-02T03:04:05Z','2020-01-02T03:04:05Z'),
            'micros':('2020-01-02T03:04:05.123456Z','2020-01-02T03:04:05.123456Z'),
            'zeroTail':('2020-01-02T03:04:05.1234560000Z','2020-01-02T03:04:05.123456Z'),
            'fortyBytes':('2020-01-02T03:04:05.1234560000000000000Z','2020-01-02T03:04:05.123456Z'),
            'negativeEpoch':('1969-12-31T23:59:59.000001Z','1969-12-31T23:59:59.000001Z'),
            'yearZero':('0000-01-02T03:04:05.000001Z','0000-01-02T03:04:05.000001Z'),
        }
        invalid={
            'lostTenth':'2020-01-02T03:04:05.1234560001Z',
            'tinyTenth':'2020-01-02T03:04:05.0000010001Z',
            'seventh':'2020-01-02T03:04:05.1234561Z',
            'ninth':'2020-01-02T03:04:05.123456001Z',
            'nineteenth':'2020-01-02T03:04:05.1234560000000000001Z',
            'tooLong':'2020-01-02T03:04:05.12345600000000000000Z',
            'zeroFraction':'2020-01-02T03:04:05.000Z',
            'longZeroFraction':'2020-01-02T03:04:05.0000000000000000000Z',
            'lowerZ':'2020-01-02T03:04:05.123456z',
            'lowerT':'2020-01-02t03:04:05.123456Z',
            'offset':'2020-01-02T03:04:05.123456+00:00',
            'leap':'2016-12-31T23:59:60Z',
            'malformed':'2020-01-32T03:04:05.123456Z',
            'null':None,
        }
        self.assertEqual(len(valid['fortyBytes'][0].encode()),40)
        self.assertEqual(len(invalid['tooLong'].encode()),41)
        before=self.jmap(tokens[0],'Email/get',{'accountId':source['id'],'ids':[email['id']],'properties':['id','receivedAt']})[1]
        make=lambda value:{'id':email['id'],'mailboxIds':{folder:True},'receivedAt':value}
        args['create']={**{key:make(value[0]) for key,value in valid.items()},**{key:make(value) for key,value in invalid.items()}}
        response=self.copy_batch(tokens[0],args);result=response['methodResponses'][0][1]
        self.assertEqual(len(response['methodResponses']),1)
        self.assertEqual(set(result['created']),set(valid));self.assertEqual(set(result['notCreated']),set(invalid))
        self.assertEqual(len({v['id'] for v in result['created'].values()}),len(valid))
        for error in result['notCreated'].values():self.assertEqual(error,{'type':'invalidProperties','properties':['receivedAt']})
        for key,created in result['created'].items():
            row=self.jmap(tokens[0],'Email/get',{'accountId':target['id'],'ids':[created['id']],'properties':['receivedAt']})[1]['list'][0]
            self.assertEqual(row['receivedAt'],valid[key][1]);self.assertEqual(self.raw_download(tokens[0],target['id'],created['blobId']),(200,BAD))
        self.assertEqual(self.copy_batch(tokens[0],args),response)
        changed=copy.deepcopy(args);changed['create']['micros']['receivedAt']=valid['zeroTail'][0]
        self.assertEqual(self.jmap(tokens[0],'Email/copy',changed)[1]['type'],'idempotencyConflict')
        self.assertEqual(self.jmap(tokens[0],'Email/query',{'accountId':target['id'],'calculateTotal':True})[1]['total'],len(valid))
        failed=copy.deepcopy(args);failed['kurrierClientMutationId']=str(uuid.uuid4());failed['create']={'bad':make(invalid['lostTenth'])};failed['onSuccessDestroyOriginal']=True
        failed=self.copy_batch(tokens[0],failed)['methodResponses'];self.assertEqual(len(failed),1);self.assertIsNone(failed[0][1]['created']);self.assertEqual(failed[0][1]['oldState'],failed[0][1]['newState'])
        self.assertEqual(self.jmap(tokens[0],'Email/get',{'accountId':source['id'],'ids':[email['id']],'properties':['id','receivedAt']})[1],before)
