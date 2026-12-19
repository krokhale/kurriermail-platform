"""Independent hosted-engine HTTP/PostgreSQL checks; no production resources or native UI claims."""
import argparse,base64,concurrent.futures,hashlib,http.client,json,os,pathlib,secrets,shutil,socket,ssl,subprocess,tempfile,time,unittest,uuid
from urllib.parse import urlsplit,urlunsplit
from hosted_submission import SubmissionCases
from hosted_threads import ThreadCases
from hosted_mime import MimeCases
from hosted_copy import CopyCases
from hosted_parse import ParseCases
from hosted_headers import HeaderCases
from hosted_header_cache import HeaderCacheCases
from hosted_get import GetCases
from hosted_mailbox_query import MailboxQueryCases
from hosted_changes import ChangesCases
from hosted_import import ImportCases
from hosted_email_query import EmailQueryCases
from hosted_email_mutation import EmailMutationCases
CONFIG=None

def b64(data):return base64.urlsafe_b64encode(data).rstrip(b'=').decode()
def port():
    with socket.socket() as s:s.bind(('127.0.0.1',0));return s.getsockname()[1]

class Hosted(EmailMutationCases, EmailQueryCases, ImportCases, ChangesCases,MailboxQueryCases,GetCases,HeaderCacheCases,HeaderCases,ParseCases,CopyCases,MimeCases,ThreadCases,SubmissionCases,unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.temp=tempfile.TemporaryDirectory(prefix='kurriermail-engine-http-');cls.root=pathlib.Path(cls.temp.name);cls.processes=[];cls.logs=[];cls.keys={};cls.secrets_used=[];cls.database_created=False;cls.addClassCleanup(cls.cleanup);cls.database='engine_test_'+uuid.uuid4().hex
        subprocess.run([CONFIG.docker,'exec',CONFIG.container,'createdb','-U','engine_dev',cls.database],check=True,capture_output=True)
        cls.database_created=True
        original=urlsplit(pathlib.Path(CONFIG.database_url_file).read_text().strip());cls.url=urlunsplit(original._replace(path='/'+cls.database));(cls.root/'db-url').write_text(cls.url);(cls.root/'db-url').chmod(0o600)
        for kid in ['management-dev','delegation-dev','limited-dev']:
            path=cls.root/(kid+'.pem');subprocess.run([CONFIG.openssl,'genpkey','-algorithm','Ed25519','-out',str(path)],check=True,capture_output=True);path.chmod(0o600)
            public=subprocess.check_output([CONFIG.openssl,'pkey','-in',str(path),'-pubout','-outform','DER']);cls.keys[kid]=(path,b64(public[-32:]))
        cls.origin_ports=[];cls.environments=[]
        for suffix in ['a','b']:
            p=port();cls.origin_ports.append(p);auth={'issuer':'urn:kurriermail:web','application':'test-'+uuid.uuid4().hex,'authIssuers':['http://127.0.0.1:4120/api/auth'],'keys':[{'kid':kid,'kind':'delegation' if kid=='delegation-dev' else 'management','x':key[1],'scopes':['provision','credentials','operations:read'] if kid=='management-dev' else []} for kid,key in cls.keys.items()]}
            (cls.root/('auth-'+suffix+'.json')).write_text(json.dumps(auth));env=dict(os.environ,KURRIER_ENGINE_DATABASE_URL_FILE=str(cls.root/'db-url'),KURRIER_ENGINE_AUTH_CONFIG=str(cls.root/('auth-'+suffix+'.json')),KURRIER_ENGINE_HTTP_ADDR='127.0.0.1:'+str(p),KURRIER_ENGINE_PUBLIC_ORIGIN=('https' if CONFIG.cert else 'http')+'://localhost:'+str(p),MAIL_ENGINE_DATA=str(cls.root/('data-'+suffix)))
            if CONFIG.cert:env.update(MAIL_ENGINE_TLS_CERT=CONFIG.cert,MAIL_ENGINE_TLS_KEY=CONFIG.key);env.pop('KURRIER_ENGINE_ALLOW_HTTP_LOOPBACK',None)
            else:env['KURRIER_ENGINE_ALLOW_HTTP_LOOPBACK']='1'
            cls.environments.append(env)
            log=(cls.root/('server-'+suffix+'.log')).open('wb');cls.logs.append(log);proc=subprocess.Popen([CONFIG.binary,'serve-hosted'],env=env,stdin=subprocess.DEVNULL,stdout=log,stderr=log);cls.processes.append(proc)
            deadline=time.monotonic()+20
            while True:
                assert proc.poll() is None,'Owned hosted service exited during startup'
                try:
                    c=cls.connect(len(cls.origin_ports)-1);c.request('GET','/health');r=c.getresponse();r.read();c.close()
                    if r.status==200:break
                except OSError:pass
                assert time.monotonic()<deadline,'Owned hosted service did not become ready';time.sleep(.05)
        cls.sequence=0;cls.secrets_used=[]
    @classmethod
    def connect(cls,server=0):
        if CONFIG.cert:return http.client.HTTPSConnection('localhost',cls.origin_ports[server],context=ssl.create_default_context(cafile=CONFIG.ca),timeout=10)
        return http.client.HTTPConnection('localhost',cls.origin_ports[server],timeout=10)
    @classmethod
    def token(cls,kind='management',changes=None,header_changes=None,kid=None):
        now=int(time.time());kid=kid or ('management-dev' if kind=='management' else 'delegation-dev');claims={'iss':'urn:kurriermail:web','aud':'urn:kurriermail:engine:'+('management' if kind=='management' else 'data'),'sub':'kurriermail-web' if kind=='management' else 'alice','purpose':'management' if kind=='management' else 'user','iat':now,'exp':now+60,'jti':str(uuid.uuid4())}
        if kind!='management':claims.update(actorIssuer='http://127.0.0.1:4120/api/auth',tenantId=str(uuid.uuid4()))
        claims.update(changes or {});header={'alg':'EdDSA','typ':'kurriermail-engine-'+('management' if kind=='management' else 'delegation')+'+jwt','kid':kid};header.update(header_changes or {});message=(b64(json.dumps(header,separators=(',',':')).encode())+'.'+b64(json.dumps(claims,separators=(',',':')).encode())).encode()
        with tempfile.NamedTemporaryFile(dir=cls.root) as payload:
            payload.write(message);payload.flush();signed=subprocess.run([CONFIG.openssl,'pkeyutl','-sign','-rawin','-inkey',str(cls.keys[kid][0]),'-in',payload.name],capture_output=True,check=True).stdout
        return message.decode()+'.'+b64(signed)
    @classmethod
    def call(cls,method,path,body=None,token=None,key=None,server=0,connection=None,raw=None,extra_headers=None):
        headers={'Authorization':'Bearer '+(token or cls.token()),'Content-Type':'application/json'}
        if method in ['PUT','POST']:headers['Idempotency-Key']=key or str(uuid.uuid4())
        headers.update(extra_headers or {});c=connection or cls.connect(server)
        try:
            c.request(method,path,body=raw if raw is not None else None if body is None else json.dumps(body).encode(),headers=headers);r=c.getresponse();data=r.read();return r.status,json.loads(data)
        finally:
            if connection is None:c.close()
    @classmethod
    def put(cls,path,body,**kwargs):
        code,data=cls.call('PUT',path,body,**kwargs);assert code==200,'Management write failed: '+str(code)+' '+str(data.get('error',{}).get('code'));return data['resource']
    @classmethod
    def fixture(cls,server=0):
        key=uuid.uuid4().hex;tenant=cls.put('/v1/tenants/t'+key,{'active':True,'displayName':'Synthetic workspace'},server=server);principals=[]
        for subject in ['alice','bob','stranger']:
            p=cls.put('/v1/principals/'+subject+key,{'authIssuer':'http://127.0.0.1:4120/api/auth','authSubject':subject+key,'active':True},server=server);cls.put('/v1/tenants/'+tenant['id']+'/members/'+p['id'],{'active':True},server=server);principals.append(p)
        account=cls.put('/v1/tenants/'+tenant['id']+'/accounts/support',{'displayName':'Support','active':True},server=server);address=cls.put('/v1/tenants/'+tenant['id']+'/addresses/support',{'accountId':account['id'],'email':'support-'+key+'@engine.test','active':True},server=server)
        for p in principals[:2]:cls.put('/v1/tenants/'+tenant['id']+'/accounts/'+account['id']+'/grants/'+p['id'],{'read':True,'modify':True,'sendAsAddressIds':[address['id']]},server=server)
        return tenant,principals,account,address
    @classmethod
    def sql(cls,statement):
        r=subprocess.run([CONFIG.docker,'exec','-i',CONFIG.container,'psql','-X','-A','-t','-U','engine_dev','-d',cls.database,'-v','ON_ERROR_STOP=1'],input=statement,text=True,capture_output=True,check=True);return r.stdout.strip()
    def test_01_management_mapping_lists_and_scope(self):
        t,ps,a,d=self.fixture();prefix='/v1/tenants/'+t['id'];code,rows=self.call('GET',prefix+'/accounts');self.assertEqual(code,200);self.assertEqual([r['id'] for r in rows['list']],[a['id']]);self.assertIsNone(rows['nextCursor'])
        for part,expected in [('members',3),('addresses',1),('accounts/'+a['id']+'/grants',2)]:self.assertEqual(len(self.call('GET',prefix+'/'+part)[1]['list']),expected)
        self.assertEqual(self.call('GET',prefix+'/accounts/support')[1]['resource']['id'],a['id'])
        self.assertEqual(self.sql("SELECT count(*) FROM engine_folders WHERE account_id='"+a['id']+"'"),'5')
        foreign,foreign_ps,foreign_a,_=self.fixture(server=1)
        self.assertEqual(self.call('GET','/v1/tenants/'+foreign['id']+'/accounts')[0],404)
        self.assertEqual(self.call('PUT',prefix+'/members/'+foreign_ps[0]['id'],{'active':True})[0],404)
        self.assertEqual(self.call('PUT',prefix+'/addresses/foreign',{'accountId':foreign_a['id'],'email':'foreign@engine.test','active':True})[0],404)
        self.assertEqual(self.call('GET',prefix+'/accounts?limit=0')[0],400);self.assertEqual(self.call('GET',prefix+'/accounts?cursor=wrong')[0],400)
    def test_02_atomic_idempotency_and_concurrent_retries(self):
        t,_,_,_=self.fixture();path='/v1/tenants/'+t['id']+'/accounts/concurrent';body={'displayName':'Concurrent','active':True};key=str(uuid.uuid4());token=self.token()
        with concurrent.futures.ThreadPoolExecutor(max_workers=8) as pool:results=list(pool.map(lambda _:self.call('PUT',path,body,key=key,token=token),range(8)))
        self.assertTrue(all(code==200 for code,_ in results));self.assertEqual(len({json.dumps(result,sort_keys=True) for _,result in results}),1)
        operation=results[0][1]['operationId'];self.assertEqual(self.call('GET','/v1/operations/'+operation)[1]['status'],'succeeded')
        self.assertEqual(self.call('PUT',path,{'displayName':'Changed','active':True},key=key)[1]['error']['code'],'idempotencyConflict')
        self.assertEqual(self.sql("SELECT count(*) FROM engine_operations WHERE idempotency_key='"+key+"'"),'1')
        bad_key=str(uuid.uuid4());self.assertEqual(self.call('PUT','/v1/tenants/'+str(uuid.uuid4())+'/accounts/missing',body,key=bad_key)[0],404);self.assertEqual(self.sql("SELECT count(*) FROM engine_operations WHERE idempotency_key='"+bad_key+"'"),'0')
    def test_03_assertion_validation_and_separation(self):
        now=int(time.time())
        for changes in [{'aud':'wrong'},{'iss':'wrong'},{'purpose':'user'},{'sub':'other-service'},{'exp':now-10,'iat':now-30},{'iat':now+30,'exp':now+60},{'exp':now+120},{'jti':'not-uuid'}]:self.assertEqual(self.call('GET','/v1/tenants',token=self.token(changes=changes))[0],401)
        for header in [{'alg':'HS256'},{'typ':'JWT'},{'kid':'unknown'},{'jku':'http://127.0.0.1:9/keys'}]:self.assertEqual(self.call('GET','/v1/tenants',token=self.token(header_changes=header))[0],401)
        self.assertEqual(self.call('GET','/v1/tenants',token=self.token('delegation'))[0],401)
        self.assertEqual(self.call('GET','/jmap/session',token=self.token())[0],401)
        self.assertEqual(self.call('GET','/v1/tenants',token=self.token(kid='limited-dev'))[0],403)
    def test_04_session_discovery_current_grants_and_no_fake_capabilities(self):
        t,ps,a,_=self.fixture();token=self.token('delegation',{'sub':ps[0]['authSubject'],'tenantId':t['id']});code,session=self.call('GET','/.well-known/jmap',token=token);self.assertEqual(code,200);self.assertIn(a['id'],session['accounts']);self.assertFalse(session['accounts'][a['id']]['isPersonal']);self.assertNotIn('urn:ietf:params:jmap:mail',session['capabilities']);self.assertNotIn('urn:ietf:params:jmap:submission',session['capabilities']);self.assertTrue(session['capabilities']['urn:kurriermail:params:jmap:mail-preview']['features']['internalSubmission']);self.assertFalse(session['capabilities']['urn:kurriermail:params:jmap:mail-preview']['features']['externalSubmission'])
        code,result=self.call('POST','/jmap',{'using':['urn:ietf:params:jmap:core'],'methodCalls':[['Core/echo',{'synthetic':'yes'},'e'],['Unimplemented/send',{},'x']]},token=token);self.assertEqual(code,200);self.assertEqual(result['methodResponses'][0],['Core/echo',{'synthetic':'yes'},'e']);self.assertEqual(result['methodResponses'][1][1]['type'],'unknownMethod')
        stranger=self.token('delegation',{'sub':ps[2]['authSubject'],'tenantId':t['id']});self.assertEqual(self.call('GET','/jmap/session',token=stranger)[1]['accounts'],{})
    def test_05_credentials_hash_only_and_replay_after_revoke(self):
        t,ps,a,_=self.fixture();secret=secrets.token_urlsafe(32);self.secrets_used.append(secret);path='/v1/tenants/'+t['id']+'/credentials/laptop';body={'principalId':ps[0]['id'],'label':'Synthetic laptop','protocols':['imap','smtp','dav'],'secret':secret};key=str(uuid.uuid4())
        code,result=self.call('PUT',path,body,key=key);self.assertEqual(code,200);self.assertTrue(secret not in json.dumps(result),'Credential secret was exposed in response');credential=result['resource'];self.assertNotIn('passwordHash',credential)
        self.assertEqual(self.call('PUT',path,body,key=key)[1],result)
        self.assertTrue(self.sql("SELECT password_hash FROM engine_credentials WHERE id='"+credential['id']+"'").startswith('$argon2id$'),'Credential was not hashed')
        stored=self.sql("SELECT result::text FROM engine_operations WHERE id='"+result['operationId']+"'");self.assertTrue(secret not in stored,'Operation persisted plaintext credential')
        self.assertEqual(self.call('POST','/v1/tenants/'+t['id']+'/credentials/'+credential['id']+'/revoke',{})[0],200)
        self.assertEqual(self.call('PUT',path,body,key=key)[0],200);self.assertFalse(self.call('GET',path)[1]['resource']['active'])
        changed=dict(body,secret=secrets.token_urlsafe(32));self.assertEqual(self.call('PUT',path,changed)[0],409)
    def test_06_grant_revoke_on_existing_http_connection_preserves_peer(self):
        t,ps,a,_=self.fixture();token=self.token('delegation',{'sub':ps[0]['authSubject'],'tenantId':t['id']});peer=self.token('delegation',{'sub':ps[1]['authSubject'],'tenantId':t['id']});connection=self.connect()
        try:
            before=self.call('GET','/jmap/session',token=token,connection=connection)[1];self.assertIn(a['id'],before['accounts']);path='/v1/tenants/'+t['id']+'/accounts/'+a['id']+'/grants/'+ps[0]['id'];self.put(path,{'read':False,'modify':False,'sendAsAddressIds':[]})
            after=self.call('GET','/jmap/session',token=token,connection=connection)[1];self.assertNotIn(a['id'],after['accounts']);self.assertNotEqual(before['state'],after['state']);self.assertIn(a['id'],self.call('GET','/jmap/session',token=peer)[1]['accounts'])
            self.put('/v1/tenants/'+t['id']+'/members/'+ps[0]['id'],{'active':False});self.assertEqual(self.call('GET','/jmap/session',token=token,connection=connection)[0],403)
        finally:connection.close()
    def test_07_invalid_rights_mapping_and_json(self):
        t,ps,a,_=self.fixture();path='/v1/tenants/'+t['id']+'/accounts/'+a['id']+'/grants/'+ps[0]['id'];self.assertEqual(self.call('PUT',path,{'read':False,'modify':True,'sendAsAddressIds':[]})[0],400)
        self.assertEqual(self.call('PUT',path,{'read':True,'modify':True,'sendAsAddressIds':[str(uuid.uuid4())]})[0],404)
        self.assertEqual(self.call('PUT','/v1/tenants/invalid',{'active':True,'displayName':'Demo','unknown':True})[0],400)
        self.assertEqual(self.call('PUT','/v1/tenants/invalid',raw=b'not-json')[0],400)
        self.assertEqual(self.call('PUT','/v1/tenants/large',raw=b'x'*70000)[0],413)
    def test_08_metadata_mappings_are_not_rebound(self):
        t,ps,a,_=self.fixture();p=ps[0];path='/v1/principals/'+p['externalKey'];self.assertEqual(self.call('PUT',path,{'authIssuer':p['authIssuer'],'authSubject':'replacement','active':True})[0],409);self.assertEqual(self.call('GET',path)[1]['resource']['authSubject'],p['authSubject'])
        prefix='/v1/tenants/'+t['id'];other=self.put(prefix+'/accounts/other',{'displayName':'Other','active':True});self.assertEqual(self.call('PUT',prefix+'/addresses/support',{'accountId':other['id'],'email':'replacement@engine.test','active':True})[0],409)
    def jmap(self,token,method,args):
        code,result=self.call('POST','/jmap',{'using':['urn:ietf:params:jmap:core','urn:kurriermail:params:jmap:mail-preview'],'methodCalls':[[method,args,'t']]},token=token);self.assertEqual(code,200);return result['methodResponses'][0]
    def raw_download(self,token,account,blob):
        c=self.connect()
        try:c.request('GET','/jmap/download/'+account+'/'+blob+'/message.eml',headers={'Authorization':'Bearer '+token});r=c.getresponse();return r.status,r.read()
        finally:c.close()
    def mail_fixture(self):
        from email.message import EmailMessage
        from email.policy import SMTP
        t,ps,a,_=self.fixture();token=self.token('delegation',{'sub':ps[0]['authSubject'],'tenantId':t['id']});m=EmailMessage(policy=SMTP);m['From']='sender@engine.test';m['To']='recipient@engine.test';m['Subject']='Unicode café 日本語';m['Message-ID']='<'+uuid.uuid4().hex+'@engine.test>';m.set_content('Byte-preserved café 日本語.\n.second line\n');raw=m.as_bytes();folders=self.jmap(token,'Mailbox/get',{'accountId':a['id']})[1];inbox=next(f['id'] for f in folders['list'] if f['role']=='inbox');code,upload=self.call('POST','/jmap/upload/'+a['id'],raw=raw,token=token,extra_headers={'Content-Type':'message/rfc822'});self.assertEqual(code,201);return t,ps,a,token,raw,folders,inbox,upload
    def test_09_exact_upload_import_shared_reads_and_changes(self):
        t,ps,a,token,raw,folders,inbox,upload=self.mail_fixture();old=self.jmap(token,'Email/get',{'accountId':a['id'],'ids':[]})[1]['state'];peer=self.token('delegation',{'sub':ps[1]['authSubject'],'tenantId':t['id']})
        self.assertEqual(self.raw_download(peer,a['id'],upload['blobId'])[0],404)
        created=self.jmap(token,'Email/import',{'accountId':a['id'],'emails':{'one':{'blobId':upload['blobId'],'mailboxIds':{inbox:True},'keywords':{}}}})[1]['created']['one'];email=created['id']
        value=self.jmap(token,'Email/get',{'accountId':a['id'],'ids':[email],'fetchAllBodyValues':True})[1]['list'][0];self.assertEqual(value['subject'],'Unicode café 日本語');self.assertTrue(any('Byte-preserved café 日本語' in b['value'] for b in value['bodyValues'].values()));self.assertEqual(value['mailboxIds'],{inbox:True});self.assertEqual(self.raw_download(peer,a['id'],value['blobId']),(200,raw))
        query=self.jmap(peer,'Email/query',{'accountId':a['id'],'filter':{'inMailbox':inbox},'calculateTotal':True})[1];self.assertEqual(query['ids'],[email]);self.assertEqual(query['total'],1);self.assertFalse(query['canCalculateChanges'])
        changes=self.jmap(peer,'Email/changes',{'accountId':a['id'],'sinceState':old})[1];self.assertEqual(changes['created'],[email]);self.assertEqual(changes['updated'],[])
        changes=self.jmap(peer,'Mailbox/changes',{'accountId':a['id'],'sinceState':folders['state']})[1];self.assertEqual(changes['updated'],[inbox]);updated=self.jmap(peer,'Mailbox/get',{'accountId':a['id'],'ids':[inbox]})[1]['list'][0];self.assertEqual(updated['totalEmails'],1);self.assertEqual(updated['unreadEmails'],1)
        duplicate=self.jmap(token,'Email/import',{'accountId':a['id'],'emails':{'two':{'blobId':upload['blobId'],'mailboxIds':{inbox:True}}}})[1]['created']['two'];self.assertNotEqual(email,duplicate['id'])
        self.assertEqual(self.sql("SELECT count(DISTINCT blob_hash) FROM engine_emails WHERE account_id='"+a['id']+"'"),'1')
    def test_10_changes_page_and_cross_account_cursor(self):
        _,_,a,token,_,_,inbox,upload=self.mail_fixture();old=self.jmap(token,'Email/get',{'accountId':a['id'],'ids':[]})[1]['state'];expected=[]
        for n in range(3):expected.append(self.jmap(token,'Email/import',{'accountId':a['id'],'emails':{str(n):{'blobId':upload['blobId'],'mailboxIds':{inbox:True}}}})[1]['created'][str(n)]['id'])
        seen=[];cursor=old
        for n in range(3):
            changes=self.jmap(token,'Email/changes',{'accountId':a['id'],'sinceState':cursor,'maxChanges':1})[1];seen+=changes['created'];cursor=changes['newState'];self.assertEqual(changes['hasMoreChanges'],n<2)
        self.assertEqual(set(seen),set(expected));self.assertEqual(len(seen),3)
        invalid=self.jmap(token,'Email/changes',{'accountId':a['id'],'sinceState':'invalid'});self.assertEqual(invalid[1]['type'],'cannotCalculateChanges')
        unsupported=self.jmap(token,'Email/query',{'accountId':a['id'],'filter':{'text':'unsupported'}});self.assertEqual(unsupported[1]['type'],'unsupportedFilter')
    def test_11_restart_and_storage_fence_preserve_mail(self):
        _,_,a,token,raw,_,inbox,upload=self.mail_fixture();created=self.jmap(token,'Email/import',{'accountId':a['id'],'emails':{'one':{'blobId':upload['blobId'],'mailboxIds':{inbox:True}}}})[1]['created']['one'];before=self.jmap(token,'Email/get',{'accountId':a['id'],'ids':[created['id']]})[1]
        process=self.processes[0];process.kill();process.wait(timeout=10);log=(self.root/'server-a-restart.log').open('wb');self.logs.append(log);process=subprocess.Popen([CONFIG.binary,'serve-hosted'],env=self.environments[0],stdin=subprocess.DEVNULL,stdout=log,stderr=log);self.processes[0]=process;deadline=time.monotonic()+10
        while True:
            self.assertIsNone(process.poll())
            try:
                if self.call('GET','/health')[0]==200:break
            except OSError:pass
            self.assertLess(time.monotonic(),deadline);time.sleep(.05)
        after=self.jmap(token,'Email/get',{'accountId':a['id'],'ids':[created['id']]})[1];self.assertEqual(after,before);self.assertEqual(self.raw_download(token,a['id'],created['blobId']),(200,raw))
        wrong=dict(self.environments[0],MAIL_ENGINE_DATA=str(self.root/'wrong-storage'));r=subprocess.run([CONFIG.binary,'serve-hosted'],env=wrong,stdin=subprocess.DEVNULL,capture_output=True,timeout=10);self.assertNotEqual(r.returncode,0);self.assertEqual(self.raw_download(token,a['id'],created['blobId']),(200,raw))
    def test_12_shared_flags_stable_move_and_tombstones(self):
        t,ps,a,token,raw,_,inbox,upload=self.mail_fixture();created=self.jmap(token,'Email/import',{'accountId':a['id'],'emails':{'one':{'blobId':upload['blobId'],'mailboxIds':{inbox:True}},'neighbor':{'blobId':upload['blobId'],'mailboxIds':{inbox:True}}}})[1]['created'];email=created['one']['id'];neighbor=created['neighbor']['id'];peer=self.token('delegation',{'sub':ps[1]['authSubject'],'tenantId':t['id']});old=self.jmap(token,'Email/get',{'accountId':a['id'],'ids':[email]})[1]['state']
        patch={'accountId':a['id'],'ifInState':old,'update':{email:{'keywords/$seen':True}}};result=self.jmap(token,'Email/set',patch);self.assertEqual(result[0],'Email/set');self.assertIn(email,result[1]['updated']);seen_state=result[1]['newState'];self.assertEqual(self.jmap(peer,'Email/get',{'accountId':a['id'],'ids':[email]})[1]['list'][0]['keywords'],{'$seen':True});self.assertEqual(self.jmap(peer,'Email/get',{'accountId':a['id'],'ids':[neighbor]})[1]['list'][0]['keywords'],{})
        repeat=self.jmap(token,'Email/set',{'accountId':a['id'],'update':{email:{'keywords/$seen':True}}})[1];self.assertEqual(repeat['newState'],seen_state);self.assertEqual(self.jmap(token,'Email/set',patch)[1]['type'],'stateMismatch')
        archive=self.jmap(token,'Mailbox/set',{'accountId':a['id'],'create':{'archive':{'name':'Archive'}}})[1]['created']['archive']['id'];before_uid=self.sql("SELECT uid FROM engine_memberships WHERE email_id='"+email+"'");self.assertTrue(before_uid.isdigit())
        moved=self.jmap(token,'Email/set',{'accountId':a['id'],'update':{email:{'mailboxIds/'+inbox:None,'mailboxIds/'+archive:True}}})[1];self.assertIn(email,moved['updated']);value=self.jmap(peer,'Email/get',{'accountId':a['id'],'ids':[email]})[1]['list'][0];self.assertEqual(value['id'],email);self.assertEqual(value['mailboxIds'],{archive:True});self.assertEqual(self.raw_download(peer,a['id'],value['blobId']),(200,raw));self.assertEqual(self.sql("SELECT uid FROM engine_memberships WHERE email_id='"+email+"'"),'1')
        self.put('/v1/tenants/'+t['id']+'/accounts/'+a['id']+'/grants/'+ps[1]['id'],{'read':True,'modify':False,'sendAsAddressIds':[]});self.assertEqual(self.jmap(peer,'Email/set',{'accountId':a['id'],'update':{email:{'keywords/$flagged':True}}})[1]['type'],'forbidden')
        self.assertEqual(self.jmap(token,'Mailbox/set',{'accountId':a['id'],'destroy':[archive]})[1]['notDestroyed'][archive]['type'],'mailboxHasEmail')
        destroyed=self.jmap(token,'Email/set',{'accountId':a['id'],'destroy':[email]})[1];self.assertEqual(destroyed['destroyed'],[email]);changes=self.jmap(peer,'Email/changes',{'accountId':a['id'],'sinceState':moved['newState']})[1];self.assertEqual(changes['destroyed'],[email]);self.assertEqual(self.jmap(peer,'Email/get',{'accountId':a['id'],'ids':[email]})[1]['notFound'],[email]);self.assertEqual(self.raw_download(peer,a['id'],value['blobId'])[0],404);self.assertEqual(self.raw_download(peer,a['id'],created['neighbor']['blobId']),(200,raw));self.assertEqual(self.jmap(token,'Mailbox/set',{'accountId':a['id'],'destroy':[archive]})[1]['destroyed'],[archive])
    def test_13_hierarchy_cycles_duplicates_and_protected_folders(self):
        _,_,a,token,_,folders,inbox,upload=self.mail_fixture();parents=self.jmap(token,'Mailbox/set',{'accountId':a['id'],'create':{'a':{'name':'Parent A'},'b':{'name':'Parent B'}}})[1]['created'];pa=parents['a']['id'];pb=parents['b']['id'];children=self.jmap(token,'Mailbox/set',{'accountId':a['id'],'create':{'a':{'name':'Child','parentId':pa},'b':{'name':'Child','parentId':pb}}})[1]['created'];ca=children['a']['id'];cb=children['b']['id'];self.assertNotEqual(ca,cb)
        duplicate=self.jmap(token,'Mailbox/set',{'accountId':a['id'],'create':{'duplicate':{'name':'Child','parentId':pa},'valid':{'name':'Other'}}})[1];self.assertEqual(duplicate['notCreated']['duplicate']['type'],'alreadyExists');self.assertIn('valid',duplicate['created'])
        cycle=self.jmap(token,'Mailbox/set',{'accountId':a['id'],'update':{pa:{'parentId':ca}}})[1];self.assertEqual(cycle['notUpdated'][pa]['type'],'invalidProperties');self.assertEqual(self.jmap(token,'Mailbox/set',{'accountId':a['id'],'destroy':[pa]})[1]['notDestroyed'][pa]['type'],'mailboxHasChild');self.assertEqual(self.jmap(token,'Mailbox/set',{'accountId':a['id'],'destroy':[inbox]})[1]['notDestroyed'][inbox]['type'],'forbidden')
        validity=self.sql("SELECT uid_validity FROM engine_folders WHERE id='"+ca+"'");self.assertIn(ca,self.jmap(token,'Mailbox/set',{'accountId':a['id'],'update':{ca:{'name':'Renamed café'}}})[1]['updated']);self.assertEqual(self.sql("SELECT uid_validity FROM engine_folders WHERE id='"+ca+"'"),validity)
        self.assertEqual(self.jmap(token,'Mailbox/set',{'accountId':a['id'],'destroy':[ca]})[1]['destroyed'],[ca]);changes=self.jmap(token,'Mailbox/changes',{'accountId':a['id'],'sinceState':folders['state']})[1];self.assertNotIn(ca,changes['created']);self.assertNotIn(ca,changes['destroyed']);self.assertIn(cb,changes['created'])
    def test_14_body_selectors_readonly_and_revoked_content_access(self):
        t,ps,a,token,_,_,inbox,upload=self.mail_fixture();email=self.jmap(token,'Email/import',{'accountId':a['id'],'emails':{'one':{'blobId':upload['blobId'],'mailboxIds':{inbox:True}}}})[1]['created']['one']['id'];default=self.jmap(token,'Email/get',{'accountId':a['id'],'ids':[email]})[1]['list'][0];self.assertEqual(default['bodyValues'],{})
        limited=self.jmap(token,'Email/get',{'accountId':a['id'],'ids':[email],'properties':['id','bodyValues'],'fetchTextBodyValues':True,'maxBodyValueBytes':4})[1]['list'][0];self.assertEqual(set(limited),{'id','bodyValues'});self.assertTrue(all(len(v['value'].encode())<=4 and v['isTruncated'] for v in limited['bodyValues'].values()))
        self.assertEqual(self.jmap(token,'Email/get',{'accountId':a['id'],'ids':[],'properties':['notAProperty']})[1]['type'],'invalidArguments')
        foreign_state=b64(('v1:'+str(uuid.uuid4())+':Email:0').encode());self.assertEqual(self.jmap(token,'Email/changes',{'accountId':a['id'],'sinceState':foreign_state})[1]['type'],'cannotCalculateChanges')
        connection=self.connect();body={'using':['urn:ietf:params:jmap:core','urn:kurriermail:params:jmap:mail-preview'],'methodCalls':[['Email/get',{'accountId':a['id'],'ids':[email]},'r']]}
        try:
            self.assertEqual(self.call('POST','/jmap',body,token=token,connection=connection)[1]['methodResponses'][0][0],'Email/get');self.put('/v1/tenants/'+t['id']+'/accounts/'+a['id']+'/grants/'+ps[0]['id'],{'read':False,'modify':False,'sendAsAddressIds':[]});self.assertEqual(self.call('POST','/jmap',body,token=token,connection=connection)[1]['methodResponses'][0][1]['type'],'accountNotFound');self.assertEqual(self.raw_download(token,a['id'],default['blobId'])[0],404)
        finally:connection.close()
        peer=self.token('delegation',{'sub':ps[1]['authSubject'],'tenantId':t['id']});self.assertEqual(self.jmap(peer,'Email/get',{'accountId':a['id'],'ids':[email]})[1]['list'][0]['id'],email)
    def open_events(self,token,query='types=Email,Mailbox&closeafter=no&ping=1'):
        connection=self.connect();connection.request('GET','/jmap/events?'+query,headers={'Authorization':'Bearer '+token});response=connection.getresponse();self.assertEqual(response.status,200);self.assertEqual(response.getheader('Content-Type'),'text/event-stream');return connection,response
    def read_event(self,response):
        event=None;data=None
        for _ in range(32):
            line=response.readline()
            if not line:return None,None
            if line.startswith(b'event: '):event=line[7:].decode().strip()
            if line.startswith(b'data: '):data=json.loads(line[6:])
            if line in [b'\n',b'\r\n'] and event:return event,data
        self.fail('Stream did not produce a bounded event frame')
    def test_15_live_changes_reconnect_and_revocation_preserves_peer(self):
        t,ps,a,token,_,_,inbox,upload=self.mail_fixture();created=self.jmap(token,'Email/import',{'accountId':a['id'],'emails':{'one':{'blobId':upload['blobId'],'mailboxIds':{inbox:True}}}})[1]['created']['one'];peer=self.token('delegation',{'sub':ps[1]['authSubject'],'tenantId':t['id']});connection,response=self.open_events(token);peer_connection,peer_response=self.open_events(peer)
        try:
            first=self.read_event(response);self.assertEqual(first[0],'state');self.assertIn(a['id'],first[1]['changed']);cursor=first[1]['changed'][a['id']]['Email'];self.assertEqual(self.read_event(peer_response)[0],'state')
            self.jmap(peer,'Email/set',{'accountId':a['id'],'update':{created['id']:{'keywords/$flagged':True}}});deadline=time.monotonic()+4
            while True:
                kind,value=self.read_event(response)
                if kind=='state':break
                self.assertLess(time.monotonic(),deadline)
            self.assertNotEqual(cursor,value['changed'][a['id']]['Email']);changes=self.jmap(token,'Email/changes',{'accountId':a['id'],'sinceState':cursor})[1];self.assertEqual(changes['updated'],[created['id']]);cursor=changes['newState']
            self.put('/v1/tenants/'+t['id']+'/accounts/'+a['id']+'/grants/'+ps[0]['id'],{'read':False,'modify':False,'sendAsAddressIds':[]});deadline=time.monotonic()+4
            while self.read_event(response)[0] is not None:self.assertLess(time.monotonic(),deadline)
            self.jmap(peer,'Email/set',{'accountId':a['id'],'update':{created['id']:{'keywords/$seen':True}}});deadline=time.monotonic()+4
            while True:
                kind,value=self.read_event(peer_response)
                if kind=='state' and value['changed'][a['id']]['Email']!=cursor:break
                self.assertLess(time.monotonic(),deadline)
            self.assertEqual(self.jmap(token,'Email/get',{'accountId':a['id'],'ids':[created['id']]})[1]['type'],'accountNotFound')
        finally:connection.close();peer_connection.close()
        reconnect,r=self.open_events(peer,'types=Email&closeafter=state&ping=0')
        try:
            event,value=self.read_event(r);self.assertEqual(event,'state');self.assertEqual(set(value['changed'][a['id']]),{'Email'});self.assertEqual(r.read(),b'');self.assertEqual(self.jmap(peer,'Email/changes',{'accountId':a['id'],'sinceState':cursor})[1]['updated'],[created['id']])
        finally:reconnect.close()
    def test_16_event_expiry_and_request_validation(self):
        t,ps,a,_,_,_,_,_=self.mail_fixture();now=int(time.time());token=self.token('delegation',{'sub':ps[0]['authSubject'],'tenantId':t['id'],'iat':now-59,'exp':now+1});connection,response=self.open_events(token,'types=*&closeafter=no&ping=0');started=time.monotonic()
        try:
            self.assertEqual(self.read_event(response)[0],'state');self.assertEqual(response.read(),b'');self.assertLess(time.monotonic()-started,7)
        finally:connection.close()
        fresh=self.token('delegation',{'sub':ps[0]['authSubject'],'tenantId':t['id']})
        for query in ['types=Unknown','closeafter=invalid','ping=-1','ping=1&ping=2']:
            self.assertEqual(self.call('GET','/jmap/events?'+query,token=fresh)[0],400)
    def test_17_failed_audit_rolls_back_memberships_flags_uids_and_changes(self):
        _,_,a,token,_,_,inbox,upload=self.mail_fixture();email=self.jmap(token,'Email/import',{'accountId':a['id'],'emails':{'one':{'blobId':upload['blobId'],'mailboxIds':{inbox:True}}}})[1]['created']['one']['id'];archive=self.jmap(token,'Mailbox/set',{'accountId':a['id'],'create':{'archive':{'name':'Archive'}}})[1]['created']['archive']['id'];before=self.jmap(token,'Email/get',{'accountId':a['id'],'ids':[email]})[1];frontier=self.sql("SELECT id,next_uid FROM engine_folders WHERE account_id='"+a['id']+"' ORDER BY id")
        self.sql("CREATE FUNCTION engine_test_audit_failure() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN IF NEW.action='email.update' THEN RAISE EXCEPTION 'synthetic_operation_fault_marker'; END IF; RETURN NEW; END $$; CREATE TRIGGER engine_test_audit_failure BEFORE INSERT ON engine_audit FOR EACH ROW EXECUTE FUNCTION engine_test_audit_failure();")
        patch={'accountId':a['id'],'update':{email:{'mailboxIds/'+inbox:None,'mailboxIds/'+archive:True,'keywords/$seen':True}}}
        try:self.assertEqual(self.jmap(token,'Email/set',patch)[1]['type'],'serverFail')
        finally:self.sql('DROP TRIGGER engine_test_audit_failure ON engine_audit; DROP FUNCTION engine_test_audit_failure();')
        self.assertEqual(self.jmap(token,'Email/get',{'accountId':a['id'],'ids':[email]})[1],before);self.assertEqual(self.sql("SELECT id,next_uid FROM engine_folders WHERE account_id='"+a['id']+"' ORDER BY id"),frontier);self.assertIn(email,self.jmap(token,'Email/set',patch)[1]['updated']);self.assertEqual(self.sql("SELECT uid FROM engine_memberships WHERE email_id='"+email+"'"),'1')
        log=(self.root/'server-a-restart.log').read_text();self.assertTrue('engine.jmap.method.completed' in log and '"outcome":"failed"' in log,'Failed method outcome was not classified');self.assertTrue('synthetic_operation_fault_marker' not in log,'Raw database fault leaked to telemetry')
    def test_18_cross_kind_signing_key_reuse_rejected_at_startup(self):
        config=json.loads((self.root/'auth-a.json').read_text());config['keys'][1]['x']=config['keys'][0]['x'];path=self.root/'bad-key-config.json';path.write_text(json.dumps(config));number=port();scheme='https' if CONFIG.cert else 'http';env=dict(self.environments[0],KURRIER_ENGINE_AUTH_CONFIG=str(path),KURRIER_ENGINE_HTTP_ADDR='127.0.0.1:'+str(number),KURRIER_ENGINE_PUBLIC_ORIGIN=scheme+'://localhost:'+str(number));result=subprocess.run([CONFIG.binary,'serve-hosted'],env=env,stdin=subprocess.DEVNULL,capture_output=True,timeout=5);self.assertNotEqual(result.returncode,0)
    def test_19_member_removal_clears_grants_credentials_without_rejoin_restore(self):
        t,ps,a,token,raw,_,inbox,upload=self.mail_fixture();alice=ps[0];peer=self.token('delegation',{'sub':ps[1]['authSubject'],'tenantId':t['id']});email=self.jmap(token,'Email/import',{'accountId':a['id'],'emails':{'one':{'blobId':upload['blobId'],'mailboxIds':{inbox:True}}}})[1]['created']['one'];secret=secrets.token_urlsafe(32);self.secrets_used.append(secret);body={'principalId':alice['id'],'label':'Synthetic laptop','protocols':['imap','dav'],'secret':secret};key=str(uuid.uuid4());path='/v1/tenants/'+t['id']+'/credentials/lifecycle';credential=self.put(path,body,key=key)
        tenant2=self.put('/v1/tenants/other'+uuid.uuid4().hex,{'active':True,'displayName':'Other synthetic workspace'});prefix2='/v1/tenants/'+tenant2['id'];self.put(prefix2+'/members/'+alice['id'],{'active':True});account2=self.put(prefix2+'/accounts/other',{'displayName':'Other','active':True});self.put(prefix2+'/accounts/'+account2['id']+'/grants/'+alice['id'],{'read':True,'modify':True,'sendAsAddressIds':[]});credential2=self.put(prefix2+'/credentials/other',body);other_token=self.token('delegation',{'sub':alice['authSubject'],'tenantId':tenant2['id']})
        prefix='/v1/tenants/'+t['id'];self.put(prefix+'/members/'+alice['id'],{'active':False});grant=self.call('GET',prefix+'/accounts/'+a['id']+'/grants/'+alice['id'])[1]['resource'];self.assertFalse(grant['read']);self.assertFalse(grant['modify']);self.assertEqual(grant['sendAsAddressIds'],[]);self.assertFalse(self.call('GET',path)[1]['resource']['active']);self.assertTrue(self.call('GET',prefix2+'/credentials/other')[1]['resource']['active']);self.assertIn(account2['id'],self.call('GET','/jmap/session',token=other_token)[1]['accounts']);self.assertEqual(self.raw_download(peer,a['id'],email['blobId']),(200,raw))
        self.put(prefix+'/members/'+alice['id'],{'active':True});self.assertEqual(self.call('GET','/jmap/session',token=token)[1]['accounts'],{});self.put(path,body,key=key);self.assertFalse(self.call('GET',path)[1]['resource']['active']);self.put(prefix+'/accounts/'+a['id']+'/grants/'+alice['id'],{'read':True,'modify':True,'sendAsAddressIds':[]});self.assertIn(a['id'],self.call('GET','/jmap/session',token=token)[1]['accounts']);self.assertFalse(self.call('GET',path)[1]['resource']['active'])
        self.put('/v1/tenants/'+t['externalKey'],{'active':False,'displayName':t['displayName']});self.assertEqual(self.call('GET','/jmap/session',token=peer)[0],403);self.put('/v1/tenants/'+t['externalKey'],{'active':True,'displayName':t['displayName']});self.assertIn(a['id'],self.call('GET','/jmap/session',token=peer)[1]['accounts']);self.assertEqual(self.call('GET',prefix2+'/credentials/other')[1]['resource']['id'],credential2['id']);self.assertEqual(self.call('GET',path)[1]['resource']['id'],credential['id'])
    def test_20_absent_headers_return_defaults_and_stamped_projection_is_immutable(self):
        t,ps,a,token,_,_,inbox,_=self.mail_fixture();raw=b'From: sender@engine.test\r\nTo: recipient@engine.test\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nSubjectless body.\r\n';code,upload=self.call('POST','/jmap/upload/'+a['id'],raw=raw,token=token,extra_headers={'Content-Type':'message/rfc822'});self.assertEqual(code,201);email=self.jmap(token,'Email/import',{'accountId':a['id'],'emails':{'one':{'blobId':upload['blobId'],'mailboxIds':{inbox:True}}}})[1]['created']['one']['id'];fields=['subject','messageId','inReplyTo','references','sentAt'];item=self.jmap(token,'Email/get',{'accountId':a['id'],'ids':[email],'properties':['id']+fields})[1]['list'][0]
        for field in fields:self.assertIn(field,item);self.assertIsNone(item[field])
        with self.assertRaises(subprocess.CalledProcessError):self.sql("UPDATE engine_emails SET parsed=parsed-'subject'-'messageId'-'inReplyTo'-'references'-'sentAt' WHERE id='"+email+"'")
        cached=self.jmap(token,'Email/get',{'accountId':a['id'],'ids':[email],'properties':['id']+fields})[1]['list'][0];self.assertEqual(cached,item)
    def dav_fixture(self,kind='addressbook',zone='UTC'):
        t,ps,_,_=self.fixture();tokens=[self.token('delegation',{'sub':p['authSubject'],'tenantId':t['id']}) for p in ps];cid=str(uuid.uuid4());path='/dav/v1/collections/'+cid;body={'kind':kind,'name':'Synthetic '+kind}
        if kind=='calendar':body['timeZone']=zone
        code,data=self.call('PUT',path,body,token=tokens[0],extra_headers={'If-None-Match':'*'});self.assertEqual(code,201,data);return t,ps,tokens,path,data['collection']
    def dav_create(self,token,path,body):
        url=path+'/objects/'+str(uuid.uuid4());code,data=self.call('PUT',url,body,token=token,extra_headers={'If-None-Match':'*'});self.assertEqual(code,201,data);return url,data['object']
    def dav_grant(self,t,p,c,read=True,modify=True):return self.put('/v1/tenants/'+t['id']+'/collections/'+c['id']+'/grants/'+p['id'],{'read':read,'modify':modify})
    def test_21_dav_collections_independent_grants_and_scope(self):
        t,ps,tokens,path,c=self.dav_fixture();self.assertTrue(c['myRights']['modify']);self.assertIsNone(c['timeZone']);session=self.call('GET','/dav/v1/session',token=tokens[0])[1];self.assertTrue(session['capabilities']['contacts']);self.assertFalse(session['capabilities']['events']);self.assertFalse(session['capabilities']['nativeDav']);self.assertFalse(session['capabilities']['scheduling'])
        self.assertEqual(self.call('GET',path)[0],401);self.assertEqual(self.call('GET',path,token=tokens[1])[0],404);self.assertEqual(self.call('GET','/dav/v1/collections',token=tokens[1])[1]['list'],[]);self.assertEqual(self.call('GET','/v1/tenants/'+t['id']+'/collections')[1]['list'][0]['id'],c['id'])
        self.dav_grant(t,ps[1],c,True,False);self.assertFalse(self.call('GET',path,token=tokens[1])[1]['collection']['myRights']['modify']);self.assertEqual(self.call('PATCH',path,{'name':'Denied'},token=tokens[1],extra_headers={'If-Match':c['etag']})[0],403)
        self.assertEqual(self.call('PATCH',path,{'name':'Renamed'},token=tokens[0])[0],412);renamed=self.call('PATCH',path,{'name':'Renamed'},token=tokens[0],extra_headers={'If-Match':c['etag']})[1]['collection'];self.assertNotEqual(renamed['etag'],c['etag']);self.assertEqual(renamed['state'],c['state']);self.assertEqual(self.call('PATCH',path,{'name':'Stale'},token=tokens[0],extra_headers={'If-Match':c['etag']})[0],412)
        foreign,_,_,_=self.fixture(server=1);self.assertEqual(self.call('GET','/v1/tenants/'+foreign['id']+'/collections')[0],404);self.assertEqual(self.call('GET',path,token=tokens[0],server=1)[0],403)
        self.assertEqual(self.call('GET','/dav/v1/collections?kind=wrong',token=tokens[0])[0],400);self.assertEqual(self.call('GET','/dav/v1/collections?limit=1&limit=2',token=tokens[0])[0],400);self.assertEqual(self.call('GET','/dav/v1/collections?limit=0',token=tokens[0])[0],400)
    def test_22_contact_roundtrip_partial_fields_and_birthdays(self):
        t,ps,tokens,path,c=self.dav_fixture();token=tokens[0];body={'contact':{'fullName':'Café, Smith; QA','givenName':'Café','familyName':'Smith','emails':[{'value':'qa@example.invalid','label':'work'}],'phones':[{'value':'+1 555 0100','label':'mobile'}],'note':'One\nTwo;three, four\\five','birthday':'--02-29'}};url,obj=self.dav_create(token,path,body);self.assertEqual(obj['contact'],body['contact']);self.assertTrue(obj['editable']);self.assertEqual(obj['uid'],url.rsplit('/',1)[1]);raw=self.call('GET',url,token=token)[1]['object']['data'];self.assertIn('BDAY:--0229\r\n',raw);self.assertIn('FN:Café\\, Smith\\; QA',raw)
        patched=self.call('PATCH',url,{'contact':{'note':'Changed'}},token=token,extra_headers={'If-Match':obj['etag']})[1]['object'];self.assertEqual(patched['contact']['fullName'],obj['contact']['fullName']);self.assertEqual(patched['contact']['birthday'],'--02-29');self.assertEqual(patched['contact']['emails'],obj['contact']['emails']);self.assertNotEqual(patched['etag'],obj['etag']);self.assertEqual(self.call('PATCH',url,{'contact':{'note':'Stale'}},token=token,extra_headers={'If-Match':obj['etag']})[0],412)
        for birthday in ['2024-02-29',None]:patched=self.call('PATCH',url,{'contact':{'birthday':birthday}},token=token,extra_headers={'If-Match':patched['etag']})[1]['object'];self.assertEqual(patched['contact']['birthday'],birthday)
        for invalid in [{'birthday':'2025-02-29'},{'birthday':'--13-01'},{'emails':[{'value':'qa','label':'invented'}]},{'fullName':'Bad\r\nUID:injection'}]:self.assertEqual(self.call('PATCH',url,{'contact':invalid},token=token,extra_headers={'If-Match':patched['etag']})[0],400)
        self.assertEqual(self.call('GET',url,token=token)[1]['object']['etag'],patched['etag']);self.assertEqual(self.call('GET',path+'/objects',token=token)[1]['list'][0]['id'],obj['id'])
    def test_23_raw_vcard_preserves_unknown_labels_and_unsupported_groups(self):
        _,_,tokens,path,_=self.dav_fixture();token=tokens[0];raw='BEGIN:VCARD\r\nVERSION:3.0\r\nUID:raw-contact\r\nFN:Original\r\nN:Family;Given;Middle;Dr;Jr\r\nitem1.EMAIL;TYPE=HOME:qa@example.invalid\r\nitem1.X-ABLabel:Custom label\r\nBDAY;X-APPLE-OMIT-YEAR=1604:1604-12-25\r\nX-UNRECOGNIZED;X-PARAM=VALUE:Keep exactly\r\nEND:VCARD\r\n';url,obj=self.dav_create(token,path,{'data':raw});self.assertEqual(self.call('GET',url,token=token)[1]['object']['data'],raw);self.assertEqual(obj['contact']['birthday'],'--12-25')
        updated=self.call('PATCH',url,{'contact':{'givenName':'New Given'}},token=token,extra_headers={'If-Match':obj['etag']})[1]['object'];saved=self.call('GET',url,token=token)[1]['object']['data'];self.assertIn('N:Family;New Given;Middle;Dr;Jr\r\n',saved);self.assertIn('ITEM1.X-ABLABEL:Custom label\r\n',saved);self.assertIn('X-UNRECOGNIZED;X-PARAM=VALUE:Keep exactly\r\n',saved)
        self.assertEqual(self.call('PATCH',url,{'contact':{'emails':[]}},token=token,extra_headers={'If-Match':updated['etag']})[1]['error']['code'],'unsupportedEdit');rebound=raw.replace('UID:raw-contact','UID:different');self.assertEqual(self.call('PUT',url,{'data':rebound},token=token,extra_headers={'If-Match':updated['etag']})[0],409)
        for birthday in ['--02-29','2024-03-01']:
            updated=self.call('PATCH',url,{'contact':{'birthday':birthday}},token=token,extra_headers={'If-Match':updated['etag']})[1]['object'];self.assertEqual(updated['contact']['birthday'],birthday);saved=self.call('GET',url,token=token)[1]['object']['data'];self.assertIn('VERSION:3.0\r\n',saved);self.assertIn('BDAY;X-APPLE-OMIT-YEAR=1604:1604-02-29' if birthday.startswith('--') else 'BDAY:2024-03-01',saved)
        group=raw.replace('UID:raw-contact','UID:group-contact').replace('FN:Original','FN:Group\r\nX-ADDRESSBOOKSERVER-KIND:group');gurl,g=self.dav_create(token,path,{'data':group});self.assertFalse(g['editable']);self.assertEqual(self.call('PATCH',gurl,{'contact':{'note':'Do not flatten'}},token=token,extra_headers={'If-Match':g['etag']})[0],409);self.assertEqual(self.call('GET',gurl,token=token)[1]['object']['data'],group)
    def test_24_calendar_all_day_dst_count_and_until(self):
        from urllib.parse import urlencode
        _,_,tokens,path,c=self.dav_fixture('calendar','America/New_York');token=tokens[0];event={'title':'Daily DST','allDay':False,'start':'2027-03-13T09:00','end':'2027-03-13T10:00','timeZone':'America/New_York','recurrenceRule':'FREQ=DAILY;COUNT=3'};url,obj=self.dav_create(token,path,{'event':event});self.assertTrue(obj['editable']);query=urlencode({'start':'2027-03-13T00:00:00Z','end':'2027-03-17T00:00:00Z'});rows=self.call('GET',path+'/objects?'+query,token=token)[1]['list'];self.assertEqual([i['start'] for i in rows[0]['occurrences']],['2027-03-13T14:00:00Z','2027-03-14T13:00:00Z','2027-03-15T13:00:00Z']);self.assertEqual(rows[0]['id'],obj['id'])
        all_day={'title':'All day','allDay':True,'start':'2027-03-13','end':'2027-03-15','timeZone':'America/New_York','recurrenceRule':None};aurl,a=self.dav_create(token,path,{'event':all_day});listed=self.call('GET',path+'/objects?'+query,token=token)[1]['list'];occ=next(r for r in listed if r['id']==a['id'])['occurrences'][0];self.assertTrue(occ['allDay']);self.assertEqual(occ['dateStart'],'2027-03-13');self.assertEqual(occ['dateEnd'],'2027-03-15');self.assertIn('DTEND;VALUE=DATE:20270315',self.call('GET',aurl,token=token)[1]['object']['data'])
        updated=self.call('PATCH',url,{'event':{'recurrenceRule':'FREQ=DAILY;UNTIL=20270314T130000Z'}},token=token,extra_headers={'If-Match':obj['etag']})[1]['object'];self.assertEqual(len(next(r for r in self.call('GET',path+'/objects?'+query,token=token)[1]['list'] if r['id']==obj['id'])['occurrences']),2);self.assertEqual(updated['event']['timeZone'],'America/New_York')
        for bad in [{'start':'2027-03-14T02:30','end':'2027-03-14T03:30'},{'start':'2027-11-07T01:30','end':'2027-11-07T02:30'},{'end':'2027-03-13T08:00'},{'timeZone':'Invented/Zone'}]:self.assertEqual(self.call('PATCH',url,{'event':bad},token=token,extra_headers={'If-Match':updated['etag']})[0],400)
        self.assertEqual(self.call('GET',url,token=token)[1]['object']['etag'],updated['etag']);self.assertEqual(self.call('GET',path+'/objects?start=2027-03-01T00:00:00Z',token=token)[0],400)
    def test_25_calendar_overrides_exact_import_and_complex_edit_rejection(self):
        from urllib.parse import urlencode
        _,_,tokens,path,_=self.dav_fixture('calendar');token=tokens[0];raw='BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//QA//EN\r\nBEGIN:VEVENT\r\nUID:recurrence-overrides\r\nDTSTAMP:20261218T000000Z\r\nDTSTART:20270101T090000Z\r\nDTEND:20270101T100000Z\r\nRRULE:FREQ=DAILY;COUNT=3\r\nEXDATE:20270102T090000Z\r\nSUMMARY:Master\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:recurrence-overrides\r\nDTSTAMP:20261218T000000Z\r\nRECURRENCE-ID:20270103T090000Z\r\nDTSTART:20270103T120000Z\r\nDTEND:20270103T130000Z\r\nSUMMARY:Override\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n';url,obj=self.dav_create(token,path,{'data':raw});self.assertFalse(obj['editable']);self.assertEqual(self.call('GET',url,token=token)[1]['object']['data'],raw);query=urlencode({'start':'2027-01-01T00:00:00Z','end':'2027-01-05T00:00:00Z'});found=self.call('GET',path+'/objects?'+query,token=token)[1]['list'][0]['occurrences'];self.assertEqual([i['start'] for i in found],['2027-01-01T09:00:00Z','2027-01-03T12:00:00Z']);self.assertEqual(found[1]['title'],'Override');self.assertEqual(found[1]['recurrenceId'],'20270103T090000Z')
        self.assertEqual(self.call('PATCH',url,{'event':{'title':'Cannot flatten'}},token=token,extra_headers={'If-Match':obj['etag']})[1]['error']['code'],'unsupportedEdit');replacement=raw.replace('SUMMARY:Master','SUMMARY:Retained series');saved=self.call('PUT',url,{'data':replacement},token=token,extra_headers={'If-Match':obj['etag']})[1]['object'];self.assertFalse(saved['editable']);self.assertEqual(self.call('GET',url,token=token)[1]['object']['data'],replacement)
    def test_26_dav_conditional_races_paging_and_tombstones(self):
        from urllib.parse import urlencode
        _,_,tokens,path,c=self.dav_fixture();token=tokens[0];url,obj=self.dav_create(token,path,{'contact':{'fullName':'Race'}})
        with concurrent.futures.ThreadPoolExecutor(max_workers=4) as pool:results=list(pool.map(lambda n:self.call('PATCH',url,{'contact':{'note':'Winner '+str(n)}},token=token,extra_headers={'If-Match':obj['etag']}),range(4)))
        self.assertEqual(sum(code==200 for code,_ in results),1);self.assertEqual(sum(code==412 for code,_ in results),3);current=self.call('GET',url,token=token)[1]['object'];self.assertEqual(current['id'],obj['id']);second,other=self.dav_create(token,path,{'contact':{'fullName':'Neighbor'}});self.assertEqual(self.call('DELETE',url,token=token,extra_headers={'If-Match':obj['etag']})[0],412);self.assertEqual(self.call('DELETE',url,token=token,extra_headers={'If-Match':current['etag']})[0],200);self.assertEqual(self.call('GET',url,token=token)[0],404);self.assertEqual(self.call('GET',second,token=token)[1]['object']['id'],other['id'])
        cursor=c['state'];events=[]
        for _ in range(4):
            change=self.call('GET',path+'/changes?'+urlencode({'sinceState':cursor,'limit':1}),token=token)[1];events+=change['changed']+change['deleted'];cursor=change['newState']
        self.assertEqual(len(events),4);self.assertEqual(events[-1],obj['id']);self.assertFalse(change['hasMoreChanges']);self.assertEqual(self.call('GET',path+'/changes?'+urlencode({'sinceState':cursor}),token=token)[1]['changed'],[])
        _,_,_,foreign,fc=self.dav_fixture();self.assertEqual(self.call('GET',path+'/changes?'+urlencode({'sinceState':fc['state']}),token=token)[0],400)
        for _ in range(3):self.dav_create(token,path,{'contact':{'fullName':'Paged'}})
        ids=[];cursor=None
        while True:
            page=self.call('GET',path+'/objects?'+urlencode({'limit':1,**({'cursor':cursor} if cursor else {})}),token=token)[1];ids+=[i['id'] for i in page['list']];cursor=page['nextCursor']
            if cursor is None:break
        self.assertEqual(len(ids),4);self.assertEqual(len(set(ids)),4)
    def test_27_dav_audit_failure_rolls_back_bytes_state_and_conditions(self):
        t,ps,tokens,path,c=self.dav_fixture();token=tokens[0];url,obj=self.dav_create(token,path,{'contact':{'fullName':'Original'}});before=self.call('GET',url,token=token)[1];state=self.call('GET',path,token=token)[1];self.sql("CREATE FUNCTION engine_dav_audit_failure() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN IF NEW.action LIKE 'dav.%' THEN RAISE EXCEPTION 'synthetic_dav_fault_marker'; END IF; RETURN NEW; END $$; CREATE TRIGGER engine_dav_audit_failure BEFORE INSERT ON engine_audit FOR EACH ROW EXECUTE FUNCTION engine_dav_audit_failure();")
        try:
            for method,body in [('PATCH',{'contact':{'note':'Must roll back'}}),('DELETE',None)]:self.assertEqual(self.call(method,url,body,token=token,extra_headers={'If-Match':obj['etag']})[0],503)
            self.assertEqual(self.call('PATCH',path,{'name':'Must roll back'},token=token,extra_headers={'If-Match':c['etag']})[0],503)
        finally:self.sql('DROP TRIGGER engine_dav_audit_failure ON engine_audit; DROP FUNCTION engine_dav_audit_failure();')
        self.assertEqual(self.call('GET',url,token=token)[1],before);self.assertEqual(self.call('GET',path,token=token)[1],state);self.assertEqual(self.call('PATCH',url,{'contact':{'note':'After recovery'}},token=token,extra_headers={'If-Match':obj['etag']})[0],200);self.assertNotIn('synthetic_dav_fault_marker',(self.root/'server-a-restart.log').read_text())
    def test_28_dav_member_remove_rejoin_connected_revocation_and_peer(self):
        t,ps,tokens,path,c=self.dav_fixture();self.dav_grant(t,ps[1],c);url,obj=self.dav_create(tokens[0],path,{'contact':{'fullName':'Shared contact'}});conn=self.connect()
        try:
            self.assertEqual(self.call('GET',url,token=tokens[0],connection=conn)[0],200);self.put('/v1/tenants/'+t['id']+'/members/'+ps[0]['id'],{'active':False});self.assertEqual(self.call('GET',url,token=tokens[0],connection=conn)[0],403);self.assertEqual(self.call('GET',url,token=tokens[1])[1]['object']['id'],obj['id']);self.put('/v1/tenants/'+t['id']+'/members/'+ps[0]['id'],{'active':True});self.assertEqual(self.call('GET',url,token=tokens[0],connection=conn)[0],404);self.assertEqual(self.call('GET','/dav/v1/collections',token=tokens[0])[1]['list'],[])
        finally:conn.close()
        self.dav_grant(t,ps[0],c);self.assertEqual(self.call('GET',url,token=tokens[0])[0],200);self.put('/v1/tenants/'+t['externalKey'],{'active':False,'displayName':t['displayName']});self.assertEqual(self.call('GET',url,token=tokens[1])[0],403);self.put('/v1/tenants/'+t['externalKey'],{'active':True,'displayName':t['displayName']});self.assertEqual(self.call('GET',url,token=tokens[1])[1]['object']['etag'],obj['etag'])
    def test_29_dav_restart_preserves_exact_bytes_etag_and_change_frontier(self):
        _,_,tokens,path,c=self.dav_fixture('calendar','Europe/London');token=tokens[0];url,obj=self.dav_create(token,path,{'event':{'title':'Survives restart','allDay':False,'start':'2027-06-01T09:00','end':'2027-06-01T10:00','timeZone':'Europe/London','recurrenceRule':'FREQ=WEEKLY;COUNT=4'}});before=self.call('GET',url,token=token)[1];frontier=self.call('GET',path,token=token)[1];process=self.processes[0];process.kill();process.wait(timeout=10);log=(self.root/'server-a-dav-restart.log').open('wb');self.logs.append(log);process=subprocess.Popen([CONFIG.binary,'serve-hosted'],env=self.environments[0],stdin=subprocess.DEVNULL,stdout=log,stderr=log);self.processes[0]=process;deadline=time.monotonic()+10
        while True:
            self.assertIsNone(process.poll())
            try:
                if self.call('GET','/health')[0]==200:break
            except OSError:pass
            self.assertLess(time.monotonic(),deadline);time.sleep(.05)
        self.assertEqual(self.call('GET',url,token=token)[1],before);self.assertEqual(self.call('GET',path,token=token)[1],frontier);self.assertEqual(self.call('PATCH',url,{'event':{'location':'After recovery'}},token=token,extra_headers={'If-Match':obj['etag']})[0],200)
    def test_30_dav_recurrence_work_and_json_limits_reject_without_mutation(self):
        from urllib.parse import urlencode
        _,_,tokens,path,c=self.dav_fixture('calendar');token=tokens[0];url,obj=self.dav_create(token,path,{'event':{'title':'Bounded series','allDay':False,'start':'2027-01-01T09:00','end':'2027-01-01T10:00','timeZone':'UTC','recurrenceRule':'FREQ=HOURLY;COUNT=2500'}});query=urlencode({'start':'2027-01-01T00:00:00Z','end':'2027-12-31T00:00:00Z'});code,value=self.call('GET',path+'/objects?'+query,token=token);self.assertEqual(code,400);self.assertEqual(value['error']['code'],'tooManyOccurrences');self.assertEqual(self.call('GET',url,token=token)[1]['object']['etag'],obj['etag']);self.assertEqual(self.call('GET',path+'/objects?'+urlencode({'start':'2027-01-01T00:00:00Z','end':'2029-01-01T00:00:00Z'}),token=token)[0],400)
        code,value=self.call('PATCH',url,{'event':{'description':'x'*(1024*1024)}},token=token,extra_headers={'If-Match':obj['etag']});self.assertEqual(code,413);self.assertEqual(value['error']['code'],'tooLarge');self.assertEqual(self.call('GET',url,token=token)[1]['object']['etag'],obj['etag'])
    def restart_hosted(self,label):
        process=self.processes[0];process.kill();process.wait(timeout=10);log=(self.root/('server-a-'+label+'.log')).open('wb');self.logs.append(log);process=subprocess.Popen([CONFIG.binary,'serve-hosted'],env=self.environments[0],stdin=subprocess.DEVNULL,stdout=log,stderr=log);self.processes[0]=process;deadline=time.monotonic()+10
        while True:
            self.assertIsNone(process.poll())
            try:
                if self.call('GET','/health')[0]==200:return
            except OSError:pass
            self.assertLess(time.monotonic(),deadline);time.sleep(.05)
    @classmethod
    def cleanup(cls):
        for p in cls.processes:
            if p.poll() is None:p.terminate();p.wait(timeout=10)
        for log in cls.logs:log.close()
        privacy_ok=True
        for path in cls.root.glob('server-*.log'):
            text=path.read_text();privacy_ok &= all(secret not in text for secret in cls.secrets_used) and all(marker not in text for marker in ['Synthetic laptop','support-','Synthetic compose','Café Sender','Compose body café','synthetic_submission_fault_marker','synthetic_dispatch_fault_marker','synthetic_draft_fault_marker','synthetic_creation_fault_marker','Synthetic thread body','Synthetic MIME attachment','résumé.bin','Attached text','Bounded MIME batch','Synthetic copy without decode','Headerless copy body','copy@example.invalid','Synthetic parsed café','Synthetic parse envelope','tiny.bin','Inner café','Legacy header first','Header fixture body','Body remains strict','Header budget','Inner header message','Exact UTF-8 bytes.','Recover unreadable','independent@example.invalid','Unchanged malformed upload','Query boundary fixture','QUERY_PRIVATE_CURSOR_MARKER','Mutation boundary fixture','MUTATION_PRIVATE_FIELD','synthetic_mutation_fault_marker'])
        try:
            if cls.database_created:subprocess.run([CONFIG.docker,'exec',CONFIG.container,'dropdb','-U','engine_dev',cls.database],check=True,capture_output=True)
        finally:cls.temp.cleanup()
        assert privacy_ok,'Private data in operational log'


if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('--binary',required=True);p.add_argument('--database-url-file',required=True);p.add_argument('--container',default='kurriermail-engine-dev-pg');p.add_argument('--docker',default=shutil.which('docker'));p.add_argument('--openssl',default=shutil.which('openssl'));p.add_argument('--cert');p.add_argument('--key');p.add_argument('--ca');CONFIG,rest=p.parse_known_args();assert CONFIG.container.startswith('kurriermail-engine-dev-');assert bool(CONFIG.cert)==bool(CONFIG.key)==bool(CONFIG.ca);unittest.main(argv=[__file__]+rest,verbosity=2)
