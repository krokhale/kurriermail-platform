"""Independent hosted-engine HTTP/PostgreSQL checks; no production resources or native UI claims."""
import argparse,base64,concurrent.futures,hashlib,http.client,json,os,pathlib,secrets,shutil,socket,ssl,subprocess,tempfile,time,unittest,uuid
from urllib.parse import urlsplit,urlunsplit
CONFIG=None

def b64(data):return base64.urlsafe_b64encode(data).rstrip(b'=').decode()
def port():
    with socket.socket() as s:s.bind(('127.0.0.1',0));return s.getsockname()[1]

class Hosted(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.temp=tempfile.TemporaryDirectory(prefix='kurriermail-engine-http-');cls.root=pathlib.Path(cls.temp.name);cls.processes=[];cls.logs=[];cls.keys={};cls.secrets_used=[];cls.database_created=False;cls.addClassCleanup(cls.cleanup);cls.database='engine_test_'+uuid.uuid4().hex
        subprocess.run([CONFIG.docker,'exec',CONFIG.container,'createdb','-U','engine_dev',cls.database],check=True,capture_output=True)
        cls.database_created=True
        original=urlsplit(pathlib.Path(CONFIG.database_url_file).read_text().strip());cls.url=urlunsplit(original._replace(path='/'+cls.database));(cls.root/'db-url').write_text(cls.url);(cls.root/'db-url').chmod(0o600)
        for kid in ['management-dev','delegation-dev','limited-dev']:
            path=cls.root/(kid+'.pem');subprocess.run([CONFIG.openssl,'genpkey','-algorithm','Ed25519','-out',str(path)],check=True,capture_output=True);path.chmod(0o600)
            public=subprocess.check_output([CONFIG.openssl,'pkey','-in',str(path),'-pubout','-outform','DER']);cls.keys[kid]=(path,b64(public[-32:]))
        cls.origin_ports=[]
        for suffix in ['a','b']:
            p=port();cls.origin_ports.append(p);auth={'issuer':'urn:kurriermail:web','application':'test-'+uuid.uuid4().hex,'authIssuers':['http://127.0.0.1:4120/api/auth'],'keys':[{'kid':kid,'kind':'delegation' if kid=='delegation-dev' else 'management','x':key[1],'scopes':['provision','credentials','operations:read'] if kid=='management-dev' else []} for kid,key in cls.keys.items()]}
            (cls.root/('auth-'+suffix+'.json')).write_text(json.dumps(auth));env=dict(os.environ,KURRIER_ENGINE_DATABASE_URL_FILE=str(cls.root/'db-url'),KURRIER_ENGINE_AUTH_CONFIG=str(cls.root/('auth-'+suffix+'.json')),KURRIER_ENGINE_HTTP_ADDR='127.0.0.1:'+str(p),KURRIER_ENGINE_PUBLIC_ORIGIN=('https' if CONFIG.cert else 'http')+'://localhost:'+str(p),MAIL_ENGINE_DATA=str(cls.root/('data-'+suffix)))
            if CONFIG.cert:env.update(MAIL_ENGINE_TLS_CERT=CONFIG.cert,MAIL_ENGINE_TLS_KEY=CONFIG.key);env.pop('KURRIER_ENGINE_ALLOW_HTTP_LOOPBACK',None)
            else:env['KURRIER_ENGINE_ALLOW_HTTP_LOOPBACK']='1'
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
        t,ps,a,_=self.fixture();token=self.token('delegation',{'sub':ps[0]['authSubject'],'tenantId':t['id']});code,session=self.call('GET','/.well-known/jmap',token=token);self.assertEqual(code,200);self.assertIn(a['id'],session['accounts']);self.assertFalse(session['accounts'][a['id']]['isPersonal']);self.assertNotIn('urn:ietf:params:jmap:mail',session['capabilities']);self.assertNotIn('urn:ietf:params:jmap:submission',session['capabilities']);self.assertFalse(session['capabilities']['urn:kurriermail:params:jmap:mail-preview']['features']['submission'])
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
    @classmethod
    def cleanup(cls):
        for p in cls.processes:
            if p.poll() is None:p.terminate();p.wait(timeout=10)
        for log in cls.logs:log.close()
        privacy_ok=True
        for path in cls.root.glob('server-*.log'):
            text=path.read_text();privacy_ok &= all(secret not in text for secret in cls.secrets_used) and 'Synthetic laptop' not in text and 'support-' not in text
        try:
            if cls.database_created:subprocess.run([CONFIG.docker,'exec',CONFIG.container,'dropdb','-U','engine_dev',cls.database],check=True,capture_output=True)
        finally:cls.temp.cleanup()
        assert privacy_ok,'Private data in operational log'


if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('--binary',required=True);p.add_argument('--database-url-file',required=True);p.add_argument('--container',default='kurriermail-engine-dev-pg');p.add_argument('--docker',default=shutil.which('docker'));p.add_argument('--openssl',default=shutil.which('openssl'));p.add_argument('--cert');p.add_argument('--key');p.add_argument('--ca');CONFIG,rest=p.parse_known_args();assert CONFIG.container.startswith('kurriermail-engine-dev-');assert bool(CONFIG.cert)==bool(CONFIG.key)==bool(CONFIG.ca);unittest.main(argv=[__file__]+rest,verbosity=2)
