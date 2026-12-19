"""Bounded DAV lifecycle exercise; disposable verified-TLS filesystem/local-S3 profiles."""
import argparse,base64,hashlib,json,os,signal,subprocess,tempfile,threading,time,uuid
from pathlib import Path
from urllib.parse import urlsplit
import dav
from protocol import StorageProxy,ProxyHandler

parser=argparse.ArgumentParser(description=__doc__)
for key in ['binary','cert','key','ca']:parser.add_argument('--'+key,required=True)
parser.add_argument('--s3-profile');parser.add_argument('--duration',type=int,default=900);parser.add_argument('--report',required=True)
args=parser.parse_args();assert 1<=args.duration<=43200
report=Path(args.report);report.parent.mkdir(parents=True,exist_ok=True);report.parent.chmod(0o700)
source=Path(__file__).resolve().parent.parent
receipt={'status':'running','pid':os.getpid(),'requested_seconds':args.duration,'cycles':0,'outages':0,'reply_losses':0,'restarts':0,'snapshots':0,'binary_sha256':hashlib.sha256(Path(args.binary).read_bytes()).hexdigest(),'source_hashes':{str(p.relative_to(source)):hashlib.sha256(p.read_bytes()).hexdigest() for p in [*source.glob('src/*.rs'),source/'Cargo.toml',source/'Cargo.lock']}}
started=time.monotonic();proxy=None;profile_temp=None;setup=False;stage='setup'
def write():
 receipt['elapsed_seconds']=round(time.monotonic()-started,3);report.write_text(json.dumps(receipt,indent=2));report.chmod(0o600)
def command(*parts,password=None):
 r=subprocess.run([args.binary,*parts],env=dav.DAV.env,input=password,text=True,capture_output=True,timeout=60);assert r.returncode==0,'local command failed'
try:
 if args.s3_profile:
  profile_temp=tempfile.TemporaryDirectory(prefix='dav-soak-profile-');profile=json.loads(Path(args.s3_profile).read_text());upstream=urlsplit(profile['endpoint']);assert upstream.hostname in ('localhost','127.0.0.1') and upstream.scheme=='http'
  proxy=StorageProxy(('127.0.0.1',dav.port()),ProxyHandler);proxy.upstream=upstream;proxy.proxy_errors=[];proxy.available=True;proxy.fail_put_response_once=False;proxy.stall_gets=False;proxy.active_stalled_gets=0;proxy.get_requests=0;proxy.stall_condition=threading.Condition();proxy.release_gets=threading.Event();proxy.release_gets.set();threading.Thread(target=proxy.serve_forever,daemon=True).start();profile['endpoint']='http://127.0.0.1:'+str(proxy.server_port);profile_path=Path(profile_temp.name)/'profile.json';profile_path.write_text(json.dumps(profile));profile_path.chmod(0o600);args.s3_profile=str(profile_path)
 dav.CONFIG=args;dav.DAV.setUpClass();setup=True;t=dav.DAV();cal=t.href();book=t.href('addressbook');uid=uuid.uuid4().hex;anchor=cal+'soak-anchor.ics';anchor_bytes=t.event(uid=uid,extra='RRULE:FREQ=DAILY;COUNT=4\r\nEXDATE:20261219T100000Z\r\n');assert t.request('PUT',anchor,anchor_bytes)[0]==201
 retained=t.href('calendar',2)+'retained.ics';retained_bytes=t.event();assert t.request('PUT',retained,retained_bytes,account=2)[0]==201
 command('dav-grant',t.accounts[2][0],t.collections[2]['calendar']['id'],t.accounts[0][0],'write',password=t.accounts[2][1]);command('disable-account',t.accounts[2][0]);assert t.request('GET',retained)[2]==retained_bytes;assert t.request('GET',retained,account=2)[0]==401
 deadline=time.monotonic()+args.duration;next_log=time.monotonic()+60;write()
 while time.monotonic()<deadline:
  cycle=receipt['cycles']+1;stage='conditional edits';name=uuid.uuid4().hex;ics=cal+name+'.ics';vcf=book+name+'.vcf';raw=t.event();card=t.card().replace(b'VERSION:3.0',b'VERSION:4.0');token=t.token(cal)
  status,headers,_=t.request('PUT',ics,raw,headers={'If-None-Match':'*'});assert status==201;etag=headers['etag'];assert t.request('PUT',ics,raw,headers={'If-Match':'"stale"'})[0]==412;assert t.request('GET',ics)[2]==raw
  assert t.request('PUT',vcf,card)[0]==201;assert t.request('GET',vcf)[2]==card
  stage='recurrence expansion';body='<C:calendar-multiget xmlns:C="'+dav.C+'" xmlns:D="DAV:"><D:prop><C:calendar-data><C:expand start="20261218T000000Z" end="20261222T000000Z"/></C:calendar-data></D:prop><D:href>'+anchor+'</D:href></C:calendar-multiget>';status,_,data=t.request('REPORT',cal,body);assert status==207;expanded=dav.xml(data).find('.//{'+dav.C+'}calendar-data').text;assert expanded.count('BEGIN:VEVENT')==3 and 'RRULE:' not in expanded
  stage='delete tombstones';assert t.request('DELETE',ics,headers={'If-Match':etag})[0]==204;status,_,data=t.sync(cal,token);assert status==207 and b'404' in data and ics.encode() in data;assert t.request('DELETE',vcf)[0]==204
  if cycle%5==0 and proxy:
   stage='storage outage';fault=cal+'fault-'+name+'.ics';fault_bytes=t.event();proxy.available=False
   try:assert t.request('PUT',fault,fault_bytes)[0] in (500,503);receipt['outages']+=1
   finally:proxy.available=True
   assert t.request('GET',fault)[0]==404;assert t.request('PUT',fault,fault_bytes)[0]==201;assert t.request('GET',fault)[2]==fault_bytes;assert t.request('DELETE',fault)[0]==204
  if cycle%7==0:
   stage='sharing and revocation';collection=t.collections[0]['addressbook']['id'];command('dav-grant',t.accounts[0][0],collection,t.accounts[1][0],'read',password=t.accounts[0][1]);assert t.request('PUT',book+'forbidden.vcf',t.card(),account=1)[0]==403;command('dav-grant',t.accounts[0][0],collection,t.accounts[1][0],'revoke',password=t.accounts[0][1]);assert t.request('PROPFIND',book,account=1)[0]==404
   if proxy:
    stage='uncertain storage reply';uncertain=cal+'uncertain-'+name+'.ics';body=t.event();proxy.fail_put_response_once=True;status=t.request('PUT',uncertain,body)[0];assert status in (201,500,503);receipt['reply_losses']+=1
    if status!=201:assert t.request('GET',uncertain)[0]==404;assert t.request('PUT',uncertain,body)[0]==201
    assert t.request('GET',uncertain)[2]==body;assert t.request('DELETE',uncertain)[0]==204
  if cycle%8==0:
   stage='hard restart';dav.DAV.child.kill();dav.DAV.child.wait(timeout=10);dav.DAV.start();assert t.request('GET',anchor)[2]==anchor_bytes;assert t.request('GET',retained)[2]==retained_bytes;receipt['restarts']+=1
  if cycle%10==0:
   stage='portable recovery';snapshot=dav.DAV.root/('snapshot-'+name);restore=dav.DAV.root/('restore-'+name);command('backup',str(snapshot));command('verify-backup',str(snapshot));command('restore-filesystem',str(snapshot),str(restore));receipt['snapshots']+=1
  receipt['cycles']=cycle;write()
  if time.monotonic()>=next_log:print(json.dumps({k:receipt[k] for k in ['status','elapsed_seconds','cycles','outages','restarts','snapshots']}),flush=True);next_log=time.monotonic()+60
  time.sleep(min(1,max(0,deadline-time.monotonic())))
 for name,h in receipt['source_hashes'].items():assert hashlib.sha256((source/name).read_bytes()).hexdigest()==h,'runtime source changed during exercise'
 assert hashlib.sha256(Path(args.binary).read_bytes()).hexdigest()==receipt['binary_sha256'],'binary changed during exercise'
 receipt['status']='passed'
except BaseException as error:
 receipt.update(status='failed',failure_stage=stage,error_type=type(error).__name__)
finally:
 if proxy:proxy.available=True
 if setup:
  try:dav.DAV.tearDownClass();receipt['owned_disposable_resources_cleaned']=True
  except BaseException as error:receipt.update(status='failed',cleanup_error_type=type(error).__name__)
 if proxy:
  proxy.shutdown();proxy.server_close();assert not proxy.proxy_errors
 if profile_temp:profile_temp.cleanup()
 write();print(json.dumps(receipt),flush=True)
raise SystemExit(0 if receipt['status']=='passed' else 1)
