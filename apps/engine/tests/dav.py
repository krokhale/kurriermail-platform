"""Independent verified-HTTPS DAV tests against disposable synthetic profiles."""
import argparse,base64,concurrent.futures,hashlib,http.client,json,os,secrets,signal,socket,sqlite3,ssl,subprocess,tempfile,time,unittest,uuid
from pathlib import Path
from contextlib import closing
from xml.etree import ElementTree as ET
CONFIG=None
D='DAV:';C='urn:ietf:params:xml:ns:caldav';A='urn:ietf:params:xml:ns:carddav'
def port():
 with socket.socket() as s:s.bind(('127.0.0.1',0));return s.getsockname()[1]
def xml(body):return ET.fromstring(body)
def query_props(*props):return '<D:prop xmlns:D="DAV:" xmlns:C="'+C+'" xmlns:A="'+A+'">'+''.join('<'+p+'/>' for p in props)+'</D:prop>'
class DAV(unittest.TestCase):
 @classmethod
 def setUpClass(cls):
  cls.temp=tempfile.TemporaryDirectory(prefix='mail-engine-dav-');cls.root=Path(cls.temp.name);cls.port=port();cls.ctx=ssl.create_default_context(cafile=CONFIG.ca);cls.env=dict(os.environ,MAIL_ENGINE_DATA=str(cls.root/'data'),MAIL_ENGINE_BLOB_BACKEND='filesystem',MAIL_ENGINE_TLS_CERT=CONFIG.cert,MAIL_ENGINE_TLS_KEY=CONFIG.key,MAIL_ENGINE_DAV_ADDR='127.0.0.1:'+str(cls.port),RUST_LOG='mail_engine=debug');cls.s3=None
  if CONFIG.s3_profile:
   import boto3
   profile=json.loads(Path(CONFIG.s3_profile).read_text());cls.s3=boto3.client('s3',endpoint_url=profile['endpoint'],region_name=profile['region'],aws_access_key_id=profile['access_key'],aws_secret_access_key=profile['secret_key']);profile['prefix']=profile['prefix']+'/dav-test-'+uuid.uuid4().hex;cls.s3_profile=profile;file=cls.root/'s3-profile.json';file.write_text(json.dumps(profile));file.chmod(0o600);cls.env.update(MAIL_ENGINE_BLOB_BACKEND='s3',MAIL_ENGINE_S3_CONFIG=str(file))
  cls.accounts=[('alice@dav.test',secrets.token_urlsafe(24)),('bob@dav.test',secrets.token_urlsafe(24)),('carol@dav.test',secrets.token_urlsafe(24))];cls.collections=[]
  for login,password in cls.accounts:
   r=subprocess.run([CONFIG.binary,'create-account',login],input=password,env=cls.env,text=True,capture_output=True);assert r.returncode==0
   r=subprocess.run([CONFIG.binary,'dav-init',login],input=password,env=cls.env,text=True,capture_output=True);assert r.returncode==0
   cls.collections.append({line.split()[0]:{'id':line.split()[1],'href':line.split()[2]} for line in r.stdout.splitlines()})
  cls.log=open(cls.root/'dav.log','w+b');cls.start()
 @classmethod
 def start(cls):
  cls.child=subprocess.Popen([CONFIG.binary,'serve-dav'],env=cls.env,stdout=cls.log,stderr=cls.log);deadline=time.monotonic()+10
  while True:
   try:
    c=http.client.HTTPSConnection('localhost',cls.port,context=cls.ctx,timeout=2);c.request('OPTIONS','/dav/');r=c.getresponse();r.read();c.close();assert r.status==200;break
   except OSError:
    if time.monotonic()>deadline:raise
    time.sleep(.05)
 @classmethod
 def stop(cls):
  if cls.child.poll() is None:cls.child.send_signal(signal.SIGINT);cls.child.wait(timeout=10)
 @classmethod
 def tearDownClass(cls):
  cls.stop();cls.log.close()
  if cls.s3:
   prefix=cls.s3_profile['prefix']+'/';bucket=cls.s3_profile['bucket'];keys=[]
   for page in cls.s3.get_paginator('list_objects_v2').paginate(Bucket=bucket,Prefix=prefix):keys.extend(o['Key'] for o in page.get('Contents',[]))
   for key in keys:assert key.startswith(prefix);cls.s3.delete_object(Bucket=bucket,Key=key)
  cls.temp.cleanup()
 def request(self,method,path,body=b'',account=0,headers=None,connection=None):
  own=connection is None;c=connection or http.client.HTTPSConnection('localhost',self.port,context=self.ctx,timeout=10);h=dict(headers or {})
  if method=='PROPFIND':h.setdefault('Depth','1')
  if account is not None:h['Authorization']='Basic '+base64.b64encode(':'.join(self.accounts[account]).encode()).decode()
  if isinstance(body,str):body=body.encode()
  c.request(method,path,body=body,headers=h);r=c.getresponse();data=r.read();result=(r.status,dict((k.lower(),v) for k,v in r.getheaders()),data)
  if own:c.close()
  return result
 def href(self,kind='calendar',account=0):return self.collections[account][kind]['href']
 def card(self,uid=None,name='Café & 日本語'):
  return ('BEGIN:VCARD\r\nVERSION:3.0\r\nUID:'+(uid or uuid.uuid4().hex)+'\r\nFN:'+name+'\r\nN:Example;Synthetic;;;\r\nEMAIL:synthetic@example.test\r\nX-KEEP:alpha\r\n beta\r\nEND:VCARD\r\n').encode()
 def event(self,uid=None,extra=''):
  return ('BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Synthetic DAV Test//EN\r\nBEGIN:VEVENT\r\nUID:'+(uid or uuid.uuid4().hex)+'\r\nDTSTAMP:20261218T000000Z\r\nDTSTART:20261218T100000Z\r\nDTEND:20261218T110000Z\r\nSUMMARY:Café & 日本語\r\n'+extra+'END:VEVENT\r\nEND:VCALENDAR\r\n').encode()
 def token(self,href):
  status,_,data=self.request('PROPFIND',href,'<D:propfind xmlns:D="DAV:">'+query_props('D:sync-token')+'</D:propfind>',headers={'Depth':'0'});self.assertEqual(status,207);return xml(data).find('.//{DAV:}sync-token').text
 def sync(self,href,token=''):
  body='<D:sync-collection xmlns:D="DAV:"><D:sync-token>'+token+'</D:sync-token><D:sync-level>1</D:sync-level>'+query_props('D:getetag')+'</D:sync-collection>';return self.request('REPORT',href,body)
 def test_01_discovery_auth_and_namespaces(self):
  status,h,_=self.request('PROPFIND','/dav/',account=None);self.assertEqual(status,401);self.assertIn('Basic',h['www-authenticate'])
  for service in ['caldav','carddav']:
   status,h,_=self.request('GET','/.well-known/'+service,account=None);self.assertEqual(status,301);self.assertEqual(h['location'],'/dav/')
  status,_,data=self.request('PROPFIND','/dav/','<D:propfind xmlns:D="DAV:">'+query_props('D:current-user-principal','C:calendar-home-set','A:addressbook-home-set')+'</D:propfind>',headers={'Depth':'0'});self.assertEqual(status,207)
  for ns,n in [(D,'current-user-principal'),(C,'calendar-home-set'),(A,'addressbook-home-set')]:self.assertTrue(xml(data).find('.//{'+ns+'}'+n+'/{DAV:}href').text.startswith('/dav/'))
  status,_,data=self.request('PROPFIND',self.href(),'<wrong:propfind xmlns:wrong="wrong"/>');self.assertEqual(status,400)
 def test_02_exact_contact_calendar_and_conflicts(self):
  for kind,raw,suffix,ctype in [('calendar',self.event(),'.ics','text/calendar'),('addressbook',self.card(),'.vcf','text/vcard')]:
   path=self.href(kind)+uuid.uuid4().hex+suffix;status,h,_=self.request('PUT',path,raw,headers={'If-None-Match':'*','Content-Type':ctype});self.assertEqual(status,201);etag=h['etag']
   status,h,data=self.request('GET',path);self.assertEqual(status,200);self.assertEqual(data,raw);self.assertEqual(etag,h['etag'])
   self.assertEqual(self.request('PUT',path,raw,headers={'If-None-Match':'*'})[0],412)
   self.assertEqual(self.request('PUT',path,raw,headers={'If-Match':'"stale"'})[0],412)
   changed=raw.replace(b'Caf',b'Updated Caf');status,h,_=self.request('PUT',path,changed,headers={'If-Match':etag});self.assertEqual(status,204);self.assertNotEqual(h['etag'],etag)
   self.assertEqual(self.request('GET',path)[2],changed)
 def test_03_sync_tombstones_and_restart(self):
  href=self.href('addressbook');before=self.token(href);path=href+uuid.uuid4().hex+'.vcf';raw=self.card();self.request('PUT',path,raw)
  status,_,data=self.sync(href,before);self.assertEqual(status,207);self.assertIn(path,ET.tostring(xml(data)).decode());next_token=xml(data).find('{DAV:}sync-token').text
  self.request('DELETE',path);self.stop();self.start();status,_,data=self.sync(href,next_token);self.assertEqual(status,207);self.assertIn(b'404',data);self.assertIn(path,ET.tostring(xml(data)).decode());self.assertEqual(self.request('GET',path)[0],404)
  self.assertEqual(self.sync(href,'urn:wrong:token')[0],403)
 def test_04_explicit_shared_grants_and_revocation(self):
  href=self.href('addressbook');id=self.collections[0]['addressbook']['id'];path=href+uuid.uuid4().hex+'.vcf';raw=self.card();self.request('PUT',path,raw)
  self.assertEqual(self.request('GET',path,account=1)[0],404)
  def grant(mode):
   r=subprocess.run([CONFIG.binary,'dav-grant',self.accounts[0][0],id,self.accounts[1][0],mode],input=self.accounts[0][1],env=self.env,text=True,capture_output=True);self.assertEqual(r.returncode,0)
  grant('read');connection=http.client.HTTPSConnection('localhost',self.port,context=self.ctx,timeout=10)
  self.assertEqual(self.request('GET',path,account=1,connection=connection)[2],raw)
  self.assertEqual(self.request('PUT',path,raw,account=1,connection=connection)[0],403)
  grant('write');self.assertEqual(self.request('PUT',path,raw,account=1,connection=connection)[0],204)
  grant('revoke');self.assertEqual(self.request('GET',path,account=1,connection=connection)[0],404);connection.close()
  self.assertEqual(self.request('GET',path,account=0)[2],raw)
 def test_05_multiget_and_recurrence_range(self):
  href=self.href();raw=self.event(extra='RRULE:FREQ=DAILY;COUNT=3\r\nEXDATE:20261219T100000Z\r\n');path=href+uuid.uuid4().hex+'.ics';self.assertEqual(self.request('PUT',path,raw)[0],201)
  body='<C:calendar-multiget xmlns:C="'+C+'" xmlns:D="DAV:">'+query_props('D:getetag','C:calendar-data')+'<D:href>'+path+'</D:href></C:calendar-multiget>'
  status,_,data=self.request('REPORT',href,body);self.assertEqual(status,207);self.assertEqual(xml(data).find('.//{'+C+'}calendar-data').text.replace('\n','\r\n').encode(),raw)
  def range_query(day):
   b='<C:calendar-query xmlns:C="'+C+'" xmlns:D="DAV:">'+query_props('D:getetag')+'<C:filter><C:comp-filter name="VCALENDAR"><C:comp-filter name="VEVENT"><C:time-range start="202612'+day+'T000000Z" end="202612'+day+'T235959Z"/></C:comp-filter></C:comp-filter></C:filter></C:calendar-query>';return self.request('REPORT',href,b)
  status,_,data=range_query('20');self.assertEqual(status,207);self.assertIn(path,ET.tostring(xml(data)).decode())
  status,_,data=range_query('19');self.assertEqual(status,207);self.assertNotIn(path,ET.tostring(xml(data)).decode())
 def test_06_query_properties_uid_conflict_and_backup(self):
  href=self.href('addressbook');uid=uuid.uuid4().hex;path=href+uid+'.vcf';raw=self.card(uid=uid,name='Needle Unique');self.request('PUT',path,raw)
  self.assertEqual(self.request('PUT',href+uuid.uuid4().hex+'.vcf',raw)[0],403)
  body='<A:addressbook-query xmlns:A="'+A+'" xmlns:D="DAV:">'+query_props('D:getetag','A:address-data')+'<A:filter><A:prop-filter name="FN"><A:text-match>Needle Unique</A:text-match></A:prop-filter></A:filter></A:addressbook-query>'
  status,_,data=self.request('REPORT',href,body);self.assertEqual(status,207);self.assertEqual(len(xml(data).findall('{DAV:}response')),1)
  backup=self.root/'dav-backup';restored=self.root/'dav-restored'
  for args in [[CONFIG.binary,'backup',str(backup)],[CONFIG.binary,'verify-backup',str(backup)],[CONFIG.binary,'restore-filesystem',str(backup),str(restored)]]:
   r=subprocess.run(args,env=self.env,capture_output=True,text=True);self.assertEqual(r.returncode,0,r.stderr)
  with closing(sqlite3.connect(restored/'metadata.sqlite')) as db:
   hashes=db.execute('select blob_hash from dav_objects').fetchall();self.assertTrue(hashes)
   for h, in hashes:self.assertEqual(hashlib.sha256((restored/'blobs'/h).read_bytes()).hexdigest(),h)
 def test_07_account_revocation(self):
  path=self.href('calendar',2);self.assertEqual(self.request('PROPFIND',path,account=2)[0],207)
  r=subprocess.run([CONFIG.binary,'disable-account',self.accounts[2][0]],env=self.env,capture_output=True);self.assertEqual(r.returncode,0)
  self.assertEqual(self.request('PROPFIND',path,account=2)[0],401);self.assertEqual(self.request('PROPFIND',self.href())[0],207)
 def test_08_collection_properties_copy_move_and_read_only_calendar(self):
  href=self.href();home=href.rstrip('/').rsplit('/',1)[0]+'/';new=home+uuid.uuid4().hex+'/'
  body='<C:mkcalendar xmlns:C="'+C+'" xmlns:D="DAV:"><D:set><D:prop><D:displayname>Second &amp; Calendar</D:displayname></D:prop></D:set></C:mkcalendar>'
  self.assertEqual(self.request('MKCALENDAR',new,body)[0],201)
  patch='<D:propertyupdate xmlns:D="DAV:" xmlns:I="http://apple.com/ns/ical/"><D:set><D:prop><I:calendar-color>#112233FF</I:calendar-color></D:prop></D:set></D:propertyupdate>'
  self.assertEqual(self.request('PROPPATCH',new,patch)[0],207)
  source=href+uuid.uuid4().hex+'.ics';raw=self.event();self.request('PUT',source,raw)
  destination=new+'copy.ics';self.assertEqual(self.request('COPY',source,headers={'Destination':'https://localhost:'+str(self.port)+destination})[0],201);self.assertEqual(self.request('GET',destination)[2],raw)
  self.assertEqual(self.request('COPY',source,headers={'Destination':destination,'Overwrite':'F'})[0],412)
  renamed=new+'renamed.ics';self.assertEqual(self.request('MOVE',destination,headers={'Destination':renamed})[0],201);self.assertEqual(self.request('GET',destination)[0],404);self.assertEqual(self.request('GET',renamed)[2],raw)
  status,h,data=self.request('GET',renamed);self.assertEqual(self.request('GET',renamed,headers={'If-None-Match':h['etag']})[0],304)
  id=self.collections[0]['calendar']['id'];r=subprocess.run([CONFIG.binary,'dav-grant',self.accounts[0][0],id,self.accounts[1][0],'read'],input=self.accounts[0][1],env=self.env,text=True,capture_output=True);self.assertEqual(r.returncode,0)
  self.assertEqual(self.request('GET',source,account=1)[2],raw);self.assertEqual(self.request('DELETE',source,account=1)[0],403)
 def test_09_dst_recurrence_and_unicode_collation(self):
  raw=self.event(extra='RRULE:FREQ=WEEKLY;COUNT=3\r\n').replace(b'DTSTART:20261218T100000Z',b'DTSTART;TZID=America/New_York:20260301T090000').replace(b'DTEND:20261218T110000Z',b'DTEND;TZID=America/New_York:20260301T100000')
  href=self.href();path=href+uuid.uuid4().hex+'.ics';self.assertEqual(self.request('PUT',path,raw)[0],201)
  body='<C:calendar-query xmlns:C="'+C+'" xmlns:D="DAV:">'+query_props('D:getetag')+'<C:filter><C:comp-filter name="VCALENDAR"><C:comp-filter name="VEVENT"><C:time-range start="20260308T130000Z" end="20260308T140000Z"/></C:comp-filter></C:comp-filter></C:filter></C:calendar-query>'
  status,_,data=self.request('REPORT',href,body);self.assertEqual(status,207);self.assertIn(path,ET.tostring(xml(data)).decode())
  href=self.href('addressbook');path=href+uuid.uuid4().hex+'.vcf';self.request('PUT',path,self.card(name='ÉLODIE UniqueCollation'))
  body='<A:addressbook-query xmlns:A="'+A+'" xmlns:D="DAV:">'+query_props('D:getetag')+'<A:filter><A:prop-filter name="FN"><A:text-match>élodie uniquecollation</A:text-match></A:prop-filter></A:filter></A:addressbook-query>'
  status,_,data=self.request('REPORT',href,body);self.assertEqual(status,207);self.assertIn(path,ET.tostring(xml(data)).decode())
 def test_10_explicit_addressbook_account_discovery(self):
  book=self.collections[0]['addressbook'];account='/dav/addressbook-accounts/'+book['id']+'/'
  body='<D:propfind xmlns:D="DAV:">'+query_props('D:current-user-principal','D:principal-URL','A:addressbook-home-set')+'</D:propfind>'
  status,_,data=self.request('PROPFIND',account,body,headers={'Depth':'0'});self.assertEqual(status,207)
  self.assertEqual(xml(data).find('.//{DAV:}current-user-principal/{DAV:}href').text,account)
  home=xml(data).find('.//{'+A+'}addressbook-home-set/{DAV:}href').text
  status,_,data=self.request('PROPFIND',home,headers={'Depth':'1'});self.assertEqual(status,207)
  books=[r.find('{DAV:}href').text for r in xml(data).findall('{DAV:}response') if r.find('.//{'+A+'}addressbook') is not None]
  self.assertEqual(books,[home+'book/'])
  scoped=home+'book/'+uuid.uuid4().hex+'.vcf';raw=self.card();self.assertEqual(self.request('PUT',scoped,raw)[0],201);self.assertEqual(self.request('GET',book['href']+scoped.rsplit('/',1)[1])[2],raw)
  status,_,data=self.sync(home+'book/');self.assertEqual(status,207);self.assertIn(scoped,ET.tostring(xml(data)).decode());self.assertEqual(self.request('DELETE',scoped)[0],204)
  self.assertEqual(self.request('PROPFIND',account,account=1)[0],404)
  id=self.collections[0]['addressbook']['id']
  for mode,expected in [('read',207),('revoke',404)]:
   r=subprocess.run([CONFIG.binary,'dav-grant',self.accounts[0][0],id,self.accounts[1][0],mode],input=self.accounts[0][1],env=self.env,text=True,capture_output=True);self.assertEqual(r.returncode,0)
   self.assertEqual(self.request('PROPFIND',account,account=1)[0],expected)
 def test_11_concurrent_conditional_write_and_parser_boundaries(self):
  path=self.href()+uuid.uuid4().hex+'.ics';raw=self.event();status,h,_=self.request('PUT',path,raw);self.assertEqual(status,201)
  candidates=[raw.replace(b'SUMMARY:',b'SUMMARY:A '),raw.replace(b'SUMMARY:',b'SUMMARY:B ')]
  def update(body):return self.request('PUT',path,body,headers={'If-Match':h['etag']})[0]
  with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:self.assertEqual(sorted(pool.map(update,candidates)),[204,412])
  self.assertIn(self.request('GET',path)[2],candidates)
  self.assertEqual(self.request('GET',path,headers={'If-Match':h['etag']})[0],412)
  status,current,_=self.request('GET',path);self.assertEqual(self.request('GET',path,headers={'If-None-Match':'W/'+current['etag']})[0],304)
  self.assertEqual(self.request('PUT',path,raw,headers={'If-None-Match':'W/'+current['etag']})[0],412)
  mixed=self.event().replace(b'BEGIN:VCALENDAR',b'begin:vcalendar').replace(b'END:VCALENDAR',b'end:vcalendar').replace(b'BEGIN:VEVENT',b'begin:vevent').replace(b'END:VEVENT',b'end:vevent').replace(b'DTSTART:',b'dtstart:')
  mixed_path=self.href()+uuid.uuid4().hex+'.ics';self.assertEqual(self.request('PUT',mixed_path,mixed)[0],201);self.assertEqual(self.request('GET',mixed_path)[2],mixed)
  invalid=mixed.replace(b'end:vevent',b'end:vcalendar');self.assertEqual(self.request('PUT',self.href()+uuid.uuid4().hex+'.ics',invalid)[0],403)
  deep=b'BEGIN:VCALENDAR\r\n'+b'BEGIN:VEVENT\r\n'*17+b'END:VEVENT\r\n'*17+b'END:VCALENDAR\r\n';self.assertEqual(self.request('PUT',self.href()+'deep.ics',deep)[0],403)
  bad=self.event().replace(b'DTSTART:20261218T100000Z',b'DTSTART:20261399T100000Z');self.assertEqual(self.request('PUT',self.href()+'bad-date.ics',bad)[0],403)
  bad=self.event(extra='RRULE:FREQ=DAILY;COUNT=invalid\r\n');self.assertEqual(self.request('PUT',self.href()+'bad-rule.ics',bad)[0],403)
 def test_12_recurrence_exceptions_and_nominal_all_day_dst(self):
  uid=uuid.uuid4().hex;raw=self.event(uid=uid,extra='RRULE:FREQ=DAILY;COUNT=3\r\n')
  override=('BEGIN:VEVENT\r\nUID:'+uid+'\r\nDTSTAMP:20261218T000000Z\r\nRECURRENCE-ID:20261219T100000Z\r\nDTSTART:20261221T100000Z\r\nDTEND:20261221T110000Z\r\nEND:VEVENT\r\n').encode();raw=raw.replace(b'END:VCALENDAR',override+b'END:VCALENDAR');path=self.href()+uuid.uuid4().hex+'.ics';self.assertEqual(self.request('PUT',path,raw)[0],201)
  def query(href,start,end):
   body='<C:calendar-query xmlns:C="'+C+'" xmlns:D="DAV:">'+query_props('D:getetag')+'<C:filter><C:comp-filter name="VCALENDAR"><C:comp-filter name="VEVENT"><C:time-range start="'+start+'" end="'+end+'"/></C:comp-filter></C:comp-filter></C:filter></C:calendar-query>';status,_,data=self.request('REPORT',href,body);self.assertEqual(status,207);return ET.tostring(xml(data)).decode()
  self.assertNotIn(path,query(self.href(),'20261219T100000Z','20261219T110000Z'));self.assertIn(path,query(self.href(),'20261221T100000Z','20261221T110000Z'))
  href=self.href();home=href.rstrip('/').rsplit('/',1)[0]+'/';special=home+uuid.uuid4().hex+'/'
  self.assertEqual(self.request('MKCALENDAR',special)[0],201)
  body='<D:propertyupdate xmlns:D="DAV:" xmlns:C="'+C+'"><D:set><D:prop><C:calendar-timezone>BEGIN:VCALENDAR\nVERSION:2.0\nBEGIN:VTIMEZONE\nTZID:America/New_York\nBEGIN:STANDARD\nDTSTART:20251102T020000\nTZOFFSETFROM:-0400\nTZOFFSETTO:-0500\nRRULE:FREQ=YEARLY;BYMONTH=11;BYDAY=1SU\nEND:STANDARD\nBEGIN:DAYLIGHT\nDTSTART:20260308T020000\nTZOFFSETFROM:-0500\nTZOFFSETTO:-0400\nRRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=2SU\nEND:DAYLIGHT\nEND:VTIMEZONE\nEND:VCALENDAR</C:calendar-timezone></D:prop></D:set></D:propertyupdate>';self.assertEqual(self.request('PROPPATCH',special,body)[0],207)
  day=self.event().replace(b'DTSTART:20261218T100000Z',b'DTSTART;VALUE=DATE:20260308').replace(b'DTEND:20261218T110000Z',b'DTEND;VALUE=DATE:20260309');daypath=special+'all-day.ics';self.assertEqual(self.request('PUT',daypath,day)[0],201)
  self.assertIn(daypath,query(special,'20260309T030000Z','20260309T033000Z'));self.assertNotIn(daypath,query(special,'20260309T043000Z','20260309T050000Z'))
 def test_13_photo_groups_and_basic_expansion(self):
  photo=base64.b64encode(bytes(range(256))*16).decode();uid=uuid.uuid4().hex
  card=('BEGIN:VCARD\r\nVERSION:3.0\r\nUID:'+uid+'\r\nFN:Photo Roundtrip\r\nPHOTO;ENCODING=b;TYPE=JPEG:'+photo+'\r\nX-APPLE-CUSTOM:preserve\r\nEND:VCARD\r\n').encode();path=self.href('addressbook')+uid+'.vcf';self.assertEqual(self.request('PUT',path,card)[0],201);self.assertEqual(self.request('GET',path)[2],card)
  for version,extra in [('3.0','X-ADDRESSBOOKSERVER-KIND:group\r\nX-ADDRESSBOOKSERVER-MEMBER:urn:uuid:'+uid+'\r\n'),('4.0','KIND:group\r\nMEMBER:urn:uuid:'+uid+'\r\n')]:
   group=self.card().replace(b'VERSION:3.0',('VERSION:'+version).encode()).replace(b'END:VCARD',(extra+'END:VCARD').encode());path=self.href('addressbook')+uuid.uuid4().hex+'.vcf';self.assertEqual(self.request('PUT',path,group)[0],201);self.assertEqual(self.request('GET',path)[2],group)
  body='<C:calendar-query xmlns:C="'+C+'" xmlns:D="DAV:"><D:prop><C:calendar-data><C:expand start="20261201T000000Z" end="20270101T000000Z"/></C:calendar-data></D:prop></C:calendar-query>';self.assertEqual(self.request('REPORT',self.href(),body)[0],207)
 def test_14_disabled_owner_preserves_other_members_and_complete_restore(self):
  owner=('owner-'+uuid.uuid4().hex+'@dav.test',secrets.token_urlsafe(24));index=len(self.accounts);self.accounts.append(owner)
  r=subprocess.run([CONFIG.binary,'create-account',owner[0]],input=owner[1],env=self.env,text=True,capture_output=True);self.assertEqual(r.returncode,0)
  r=subprocess.run([CONFIG.binary,'dav-init',owner[0]],input=owner[1],env=self.env,text=True,capture_output=True);self.assertEqual(r.returncode,0)
  collections={line.split()[0]:{'id':line.split()[1],'href':line.split()[2]} for line in r.stdout.splitlines()};paths=[]
  for kind,raw,suffix in [('calendar',self.event(),'.ics'),('addressbook',self.card(),'.vcf')]:
   c=collections[kind];path=c['href']+'retained'+suffix;self.assertEqual(self.request('PUT',path,raw,account=index)[0],201)
   r=subprocess.run([CONFIG.binary,'dav-grant',owner[0],c['id'],self.accounts[0][0],'write'],input=owner[1],env=self.env,text=True,capture_output=True);self.assertEqual(r.returncode,0);paths.append((path,raw))
  r=subprocess.run([CONFIG.binary,'disable-account',owner[0]],env=self.env,capture_output=True);self.assertEqual(r.returncode,0)
  for path,raw in paths:
   self.assertEqual(self.request('GET',path,account=index)[0],401);self.assertEqual(self.request('GET',path)[2],raw)
   self.assertEqual(self.request('PUT',path,raw)[0],204);self.assertEqual(self.request('DELETE',path.rsplit('/',1)[0]+'/')[0],403)
  backup=self.root/'shared-owner-backup';restored=self.root/'shared-owner-restored'
  for args in [[CONFIG.binary,'backup',str(backup)],[CONFIG.binary,'restore-filesystem',str(backup),str(restored)]]:
   r=subprocess.run(args,env=self.env,capture_output=True,text=True);self.assertEqual(r.returncode,0,r.stderr)
  with closing(sqlite3.connect(self.root/'data/metadata.sqlite')) as original, closing(sqlite3.connect(restored/'metadata.sqlite')) as restored_db:
   for table in ['principals','dav_collections','dav_grants','dav_objects','dav_changes']:
    self.assertEqual(sorted(original.execute('SELECT * FROM '+table).fetchall()),sorted(restored_db.execute('SELECT * FROM '+table).fetchall()))
 def test_15_xml_response_bounds_preserve_raw_resource(self):
  href=self.href('addressbook');path=href+uuid.uuid4().hex+'.vcf';raw=self.card().replace(b'END:VCARD',b'NOTE:'+b'&'*(7*1024*1024)+b'\r\nEND:VCARD')
  self.assertEqual(self.request('PUT',path,raw)[0],201);self.assertEqual(self.request('GET',path)[2],raw)
  requests=[
   '<A:addressbook-multiget xmlns:A="'+A+'" xmlns:D="DAV:">'+query_props('A:address-data')+'<D:href>'+path+'</D:href></A:addressbook-multiget>',
   '<A:addressbook-query xmlns:A="'+A+'" xmlns:D="DAV:">'+query_props('A:address-data')+'</A:addressbook-query>',
   '<D:sync-collection xmlns:D="DAV:"><D:sync-token/><D:sync-level>1</D:sync-level>'+query_props('A:address-data')+'</D:sync-collection>']
  for body in requests:self.assertEqual(self.request('REPORT',href,body)[0],507)
  self.assertEqual(self.request('DELETE',path)[0],204)
 def test_16_projection_expansion_and_format_negotiation(self):
  href=self.href();path=href+uuid.uuid4().hex+'.ics';raw=self.event(extra='RRULE:FREQ=DAILY;COUNT=3\r\nEXDATE:20261219T100000Z\r\n');self.assertEqual(self.request('PUT',path,raw)[0],201)
  def fetch(data):
   body='<C:calendar-multiget xmlns:C="'+C+'" xmlns:D="DAV:"><D:prop>'+data+'</D:prop><D:href>'+path+'</D:href></C:calendar-multiget>';status,_,body=self.request('REPORT',href,body);self.assertEqual(status,207);return xml(body).find('.//{'+C+'}calendar-data').text
  full=fetch('<C:calendar-data content-type="text/calendar" version="2.0"/>');self.assertEqual(full.replace('\n','\r\n').encode(),raw)
  expanded=fetch('<C:calendar-data><C:expand start="20261218T000000Z" end="20261222T000000Z"/></C:calendar-data>');self.assertEqual(expanded.count('BEGIN:VEVENT'),2);self.assertNotIn('RRULE:',expanded);self.assertNotIn('VTIMEZONE',expanded);self.assertIn('20261220T100000Z',expanded)
  selected=fetch('<C:calendar-data><C:comp name="VCALENDAR"><C:prop name="VERSION"/><C:comp name="VEVENT"><C:prop name="UID"/><C:prop name="SUMMARY" novalue="yes"/></C:comp></C:comp></C:calendar-data>');self.assertIn('SUMMARY:',selected);self.assertNotIn('DTSTART:',selected);self.assertNotIn('Café',selected);self.assertEqual(self.request('GET',path)[2],raw)
  href=self.href('addressbook');path=href+uuid.uuid4().hex+'.vcf';card=self.card().replace(b'END:VCARD',b'item1.EMAIL;TYPE=WORK:work@dav.test\r\nEND:VCARD');self.request('PUT',path,card)
  body='<A:addressbook-multiget xmlns:A="'+A+'" xmlns:D="DAV:"><D:prop><A:address-data content-type="text/vcard" version="4.0"><A:prop name="VERSION"/><A:prop name="FN"/><A:prop name="EMAIL" novalue="yes"/></A:address-data></D:prop><D:href>'+path+'</D:href></A:addressbook-multiget>';status,_,data=self.request('REPORT',href,body);self.assertEqual(status,207);text=xml(data).find('.//{'+A+'}address-data').text;self.assertIn('VERSION:4.0',text);self.assertIn('ITEM1.EMAIL;TYPE=WORK:',text);self.assertNotIn('work@dav.test',text);self.assertNotIn('UID:',text)
 def test_17_structured_properties_atomic_failure_and_uid_identity(self):
  href=self.href();body='<D:propertyupdate xmlns:D="DAV:" xmlns:X="urn:engine:custom" xmlns:C="'+C+'"><D:set><D:prop><X:setting xml:lang="en"><X:child mode="one">A &amp; B</X:child></X:setting><C:schedule-calendar-transp><C:opaque/></C:schedule-calendar-transp></D:prop></D:set></D:propertyupdate>';status,_,data=self.request('PROPPATCH',href,body);self.assertEqual(status,207);self.assertNotIn(b'403',data)
  body='<D:propfind xmlns:D="DAV:" xmlns:X="urn:engine:custom" xmlns:C="'+C+'"><D:prop><X:setting/><C:schedule-calendar-transp/></D:prop></D:propfind>';status,_,data=self.request('PROPFIND',href,body);self.assertEqual(status,207);self.assertEqual(xml(data).find('.//{urn:engine:custom}setting/{urn:engine:custom}child').text,'A & B');self.assertIsNotNone(xml(data).find('.//{'+C+'}opaque'))
  patch='<D:propertyupdate xmlns:D="DAV:" xmlns:X="urn:engine:custom"><D:set><D:prop><X:setting>Wrong</X:setting><D:resourcetype/></D:prop></D:set></D:propertyupdate>';status,_,data=self.request('PROPPATCH',href,patch);self.assertEqual(status,207);self.assertIn(b'403',data);self.assertIn(b'424',data);self.assertEqual(xml(self.request('PROPFIND',href,body)[2]).find('.//{urn:engine:custom}child').text,'A & B')
  remove='<D:propertyupdate xmlns:D="DAV:" xmlns:X="urn:engine:custom"><D:remove><D:prop><X:setting/></D:prop></D:remove></D:propertyupdate>';status,_,data=self.request('PROPPATCH',href,remove);self.assertEqual(status,207);self.assertIn(b'200',data);self.assertNotIn(b'404',data)
  for kind,raw,suffix in [('calendar',self.event(),'.ics'),('addressbook',self.card(),'.vcf')]:
   path=self.href(kind)+uuid.uuid4().hex+suffix;self.request('PUT',path,raw);changed=raw.replace(b'UID:',b'UID:new-');self.assertEqual(self.request('PUT',path,changed)[0],403);self.assertEqual(self.request('GET',path)[2],raw)
 def test_18_calendar_and_card_parameter_filters(self):
  href=self.href();path=href+uuid.uuid4().hex+'.ics';self.request('PUT',path,self.event(extra='ATTENDEE;PARTSTAT=ACCEPTED:mailto:person@dav.test\r\nLOCATION:UniqueFilterRoom\r\n'))
  filter='<C:filter><C:comp-filter name="VCALENDAR"><C:comp-filter name="VEVENT"><C:time-range start="20261218T100000Z" end="20261218T110000Z"/><C:prop-filter name="LOCATION"><C:text-match>uniquefilterroom</C:text-match></C:prop-filter><C:prop-filter name="ATTENDEE"><C:param-filter name="PARTSTAT"><C:text-match>ACCEPTED</C:text-match></C:param-filter></C:prop-filter></C:comp-filter></C:comp-filter></C:filter>'
  body='<C:calendar-query xmlns:C="'+C+'" xmlns:D="DAV:">'+query_props('D:getetag')+filter+'</C:calendar-query>';status,_,data=self.request('REPORT',href,body);self.assertEqual(status,207);self.assertEqual([r.find('{DAV:}href').text for r in xml(data)], [path])
  href=self.href('addressbook');path=href+uuid.uuid4().hex+'.vcf';raw=self.card(name='Unique Parameter Contact').replace(b'EMAIL:synthetic@example.test',b'item1.EMAIL;TYPE=WORK:work@dav.test\r\nitem2.EMAIL;TYPE=HOME:home@dav.test');self.request('PUT',path,raw)
  filter='<A:filter test="allof"><A:prop-filter name="FN"><A:text-match>Unique Parameter Contact</A:text-match></A:prop-filter><A:prop-filter name="EMAIL" test="allof"><A:param-filter name="TYPE"><A:text-match>HOME</A:text-match></A:param-filter><A:text-match negate-condition="yes">work@</A:text-match></A:prop-filter></A:filter>'
  body='<A:addressbook-query xmlns:A="'+A+'" xmlns:D="DAV:">'+query_props('D:getetag')+filter+'</A:addressbook-query>';status,_,data=self.request('REPORT',href,body);self.assertEqual(status,207);self.assertEqual([r.find('{DAV:}href').text for r in xml(data)], [path])
  self.assertNotIn(path,self.request('REPORT',href,body.replace('>HOME<','>WORK<'))[2].decode())
 def test_19_shared_appearance_and_owner_principal_are_scoped(self):
  c=self.collections[0]['calendar'];href=c['href'];id=c['id'];owner=href.split('/')[3]
  r=subprocess.run([CONFIG.binary,'dav-grant',self.accounts[0][0],id,self.accounts[1][0],'read'],input=self.accounts[0][1],env=self.env,text=True,capture_output=True);self.assertEqual(r.returncode,0)
  color='<D:propertyupdate xmlns:D="DAV:" xmlns:I="http://apple.com/ns/ical/"><D:set><D:prop><I:calendar-color>#AABBCCFF</I:calendar-color></D:prop></D:set></D:propertyupdate>';self.assertEqual(self.request('PROPPATCH',href,color,account=1)[0],207)
  props='<D:propfind xmlns:D="DAV:" xmlns:I="http://apple.com/ns/ical/"><D:prop><I:calendar-color/></D:prop></D:propfind>'
  self.assertEqual(xml(self.request('PROPFIND',href,props,account=1)[2]).find('.//{http://apple.com/ns/ical/}calendar-color').text,'#AABBCCFF');self.assertNotEqual(xml(self.request('PROPFIND',href,props)[2]).find('.//{http://apple.com/ns/ical/}calendar-color').text,'#AABBCCFF')
  self.assertEqual(self.request('PUT',href+'denied.ics',self.event(),account=1)[0],403)
  principal='/dav/principals/'+owner+'/';self.assertEqual(self.request('PROPFIND',principal,account=1)[0],207)
  r=subprocess.run([CONFIG.binary,'dav-grant',self.accounts[0][0],id,self.accounts[1][0],'revoke'],input=self.accounts[0][1],env=self.env,text=True,capture_output=True);self.assertEqual(r.returncode,0);self.assertEqual(self.request('PROPFIND',principal,account=1)[0],404)
 def test_20_ranged_overrides_and_rdate_periods_expand_correctly(self):
  href=self.href();uid=uuid.uuid4().hex;master=self.event(uid=uid,extra='RRULE:FREQ=DAILY;COUNT=5\r\n')
  changed=self.event(uid=uid,extra='RECURRENCE-ID;RANGE=THISANDFUTURE:20261220T100000Z\r\n').replace(b'DTSTART:20261218T100000Z',b'DTSTART:20261220T120000Z').replace(b'DTEND:20261218T110000Z',b'DTEND:20261220T133000Z');changed=changed.split(b'BEGIN:VEVENT',1)[1].split(b'END:VCALENDAR',1)[0];raw=master.replace(b'END:VCALENDAR',b'BEGIN:VEVENT'+changed+b'END:VCALENDAR');path=href+uuid.uuid4().hex+'.ics';self.assertEqual(self.request('PUT',path,raw)[0],201)
  body='<C:calendar-multiget xmlns:C="'+C+'" xmlns:D="DAV:"><D:prop><C:calendar-data><C:expand start="20261222T120000Z" end="20261222T133000Z"/></C:calendar-data></D:prop><D:href>'+path+'</D:href></C:calendar-multiget>';status,_,data=self.request('REPORT',href,body);self.assertEqual(status,207);text=xml(data).find('.//{'+C+'}calendar-data').text;self.assertEqual(text.count('BEGIN:VEVENT'),1);self.assertIn('DTSTART:20261222T120000Z',text);self.assertIn('DTEND:20261222T133000Z',text);self.assertIn('RECURRENCE-ID:20261222T100000Z',text)
 def test_21_delete_recreate_sync_and_default_vcard_conversion(self):
  href=self.href('addressbook');path=href+uuid.uuid4().hex+'.vcf';raw=self.card().replace(b'VERSION:3.0',b'VERSION:4.0');self.assertEqual(self.request('PUT',path,raw)[0],201);token=self.token(href);self.request('DELETE',path);status,_,data=self.sync(href,token);self.assertIn(b'404',data);token=xml(data).find('{DAV:}sync-token').text;self.request('PUT',path,raw);status,_,data=self.sync(href,token);self.assertEqual(status,207);self.assertIn(path,data.decode());self.assertNotIn(b'404',data)
  body='<A:addressbook-multiget xmlns:A="'+A+'" xmlns:D="DAV:"><D:prop><A:address-data/></D:prop><D:href>'+path+'</D:href></A:addressbook-multiget>';status,_,data=self.request('REPORT',href,body);self.assertEqual(status,207);self.assertIn('VERSION:3.0',xml(data).find('.//{'+A+'}address-data').text);self.assertEqual(self.request('GET',path)[2],raw)
 def test_22_apple_generated_series_match_original_and_overridden_days(self):
  href=self.href();paths={}
  for name in ['apple-daily','apple-future','apple-all-day']:
   raw=(Path(__file__).parent/'fixtures/dav'/(name+'.ics')).read_bytes();path=href+uuid.uuid4().hex+'.ics';self.assertEqual(self.request('PUT',path,raw)[0],201);self.assertEqual(self.request('GET',path)[2],raw);paths[name]=path
  for day,names in [('18',['apple-daily']),('19',['apple-daily']),('20',['apple-future','apple-all-day']),('21',[]),('22',['apple-future']),('28',[])]:
   begin='202612'+day+'T000000Z';end='202612'+str(int(day)+1)+'T000000Z';body='<C:calendar-query xmlns:C="'+C+'" xmlns:D="DAV:">'+query_props('D:getetag')+'<C:filter><C:comp-filter name="VCALENDAR"><C:comp-filter name="VEVENT"><C:time-range start="'+begin+'" end="'+end+'"/><C:prop-filter name="SUMMARY"><C:text-match>DAV Native</C:text-match></C:prop-filter></C:comp-filter></C:comp-filter></C:filter></C:calendar-query>';status,_,data=self.request('REPORT',href,body);self.assertEqual(status,207);self.assertEqual(set(r.find('{DAV:}href').text for r in xml(data)),set(paths[n] for n in names))
 def test_23_custom_timezone_and_dst_count_through_http(self):
  zone='BEGIN:VTIMEZONE\r\nTZID:Engine/Custom\r\nBEGIN:STANDARD\r\nDTSTART:20251102T020000\r\nTZOFFSETFROM:-0400\r\nTZOFFSETTO:-0500\r\nRRULE:FREQ=YEARLY;BYMONTH=11;BYDAY=1SU\r\nEND:STANDARD\r\nBEGIN:DAYLIGHT\r\nDTSTART:20260308T020000\r\nTZOFFSETFROM:-0500\r\nTZOFFSETTO:-0400\r\nRRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=2SU\r\nEND:DAYLIGHT\r\nEND:VTIMEZONE\r\n'
  raw=self.event(extra='RRULE:FREQ=DAILY;COUNT=3\r\n').replace(b'BEGIN:VEVENT',zone.encode()+b'BEGIN:VEVENT').replace(b'DTSTART:20261218T100000Z',b'DTSTART;TZID=Engine/Custom:20260307T023000').replace(b'DTEND:20261218T110000Z',b'DTEND;TZID=Engine/Custom:20260307T033000');href=self.href();path=href+uuid.uuid4().hex+'.ics';self.assertEqual(self.request('PUT',path,raw)[0],201)
  body='<C:calendar-multiget xmlns:C="'+C+'" xmlns:D="DAV:"><D:prop><C:calendar-data><C:expand start="20260307T000000Z" end="20260311T000000Z"/></C:calendar-data></D:prop><D:href>'+path+'</D:href></C:calendar-multiget>';status,_,data=self.request('REPORT',href,body);self.assertEqual(status,207);text=xml(data).find('.//{'+C+'}calendar-data').text;self.assertEqual(text.count('BEGIN:VEVENT'),3);self.assertIn('DTSTART:20260307T073000Z',text);self.assertIn('DTSTART:20260309T063000Z',text);self.assertIn('DTSTART:20260310T063000Z',text);self.assertNotIn('DTSTART:20260308',text);self.assertNotIn('TZID=',text)
 def test_24_semantic_validation_and_empty_collection_filters(self):
  href=self.href();raw=self.event(extra='RRULE:FREQ=DAILY;COUNT=2;UNTIL=20261220T100000Z\r\n');self.assertEqual(self.request('PUT',href+'invalid-count-until.ics',raw)[0],403)
  raw=self.event(extra='DURATION:-PT1H\r\n');self.assertEqual(self.request('PUT',href+'invalid-duration.ics',raw)[0],403)
  day=self.event(extra='RRULE:FREQ=DAILY;UNTIL=20261220\r\n').replace(b'DTSTART:20261218T100000Z',b'DTSTART;VALUE=DATE:20261218').replace(b'DTEND:20261218T110000Z',b'DTEND;VALUE=DATE:20261219');self.assertEqual(self.request('PUT',href+uuid.uuid4().hex+'.ics',day)[0],201)
  home=href.rstrip('/').rsplit('/',1)[0]+'/';empty=home+uuid.uuid4().hex+'/';self.assertEqual(self.request('MKCALENDAR',empty)[0],201)
  for filter,expected in [('<C:filter><C:comp-filter name="VCALENDAR"><C:comp-filter name="VEVENT"><C:time-range/></C:comp-filter></C:comp-filter></C:filter>',400),('<C:filter><C:comp-filter name="VCALENDAR"><C:comp-filter name="VEVENT"><C:prop-filter name="SUMMARY"><C:text-match collation="unknown">x</C:text-match></C:prop-filter></C:comp-filter></C:comp-filter></C:filter>',403)]:
   body='<C:calendar-query xmlns:C="'+C+'" xmlns:D="DAV:">'+query_props('D:getetag')+filter+'</C:calendar-query>';self.assertEqual(self.request('REPORT',empty,body)[0],expected)
 def test_25_vcard_photo_group_birthday_and_preference_conversion(self):
  uid=uuid.uuid4().hex;payload=base64.b64encode((Path(__file__).parent/'fixtures/dav/contact-photo.png').read_bytes()).decode();raw=('BEGIN:VCARD\r\nVERSION:4.0\r\nUID:'+uid+'\r\nFN:Format Negotiation QA\r\nN:QA;Format;;;\r\nBDAY:--0416\r\nTEL;VALUE=uri;PREF=1:tel:+15550100100\r\nPHOTO:data:image/png;base64,'+payload+'\r\nKIND:group\r\nMEMBER:urn:uuid:member-format-qa\r\nX-KEEP:preserved\r\nEND:VCARD\r\n').encode();href=self.href('addressbook');path=href+uid+'.vcf';self.assertEqual(self.request('PUT',path,raw)[0],201)
  def fetch(version):
   body='<A:addressbook-multiget xmlns:A="'+A+'" xmlns:D="DAV:"><D:prop><A:address-data version="'+version+'"/></D:prop><D:href>'+path+'</D:href></A:addressbook-multiget>';status,_,data=self.request('REPORT',href,body);self.assertEqual(status,207);return xml(data).find('.//{'+A+'}address-data').text
  text=fetch('3.0');self.assertIn('VERSION:3.0',text);self.assertIn('BDAY;X-APPLE-OMIT-YEAR=1604:1604-04-16',text);self.assertIn('TEL;TYPE=PREF:+15550100100',text);self.assertIn('PHOTO;ENCODING=b;TYPE=PNG:',text);self.assertIn('X-ADDRESSBOOKSERVER-KIND:group',text);self.assertIn('X-ADDRESSBOOKSERVER-MEMBER:urn:uuid:member-format-qa',text);self.assertEqual(fetch('4.0').replace('\n','\r\n').encode(),raw)
  converted=text.replace('\n','\r\n').encode();self.assertEqual(self.request('PUT',path,converted)[0],204);again=fetch('4.0');self.assertIn('BDAY:--0416',again);self.assertIn('PHOTO;VALUE=uri:data:image/png;base64,',again);self.assertIn('KIND:group',again);self.assertIn('MEMBER:urn:uuid:member-format-qa',again);self.assertIn('X-KEEP:preserved',again)
 def test_26_limit_recurrence_set_retains_moved_and_prior_range_overrides(self):
  uid=uuid.uuid4().hex;raw=self.event(uid=uid,extra='RRULE:FREQ=DAILY;COUNT=10\r\n')
  for rid,start,title,parameter in [('20','20','Range shift',';RANGE=THISANDFUTURE'),('21','25','Moved exception',''),('22','22','Unrelated exception','')]:
   changed=self.event(uid=uid,extra='RECURRENCE-ID'+parameter+':202612'+rid+'T100000Z\r\n').replace(b'DTSTART:20261218T100000Z',('DTSTART:202612'+start+'T120000Z').encode()).replace(b'DTEND:20261218T110000Z',('DTEND:202612'+start+'T130000Z').encode()).replace('SUMMARY:Café & 日本語'.encode(),('SUMMARY:'+title).encode());event=b'BEGIN:VEVENT'+changed.split(b'BEGIN:VEVENT',1)[1].split(b'END:VCALENDAR',1)[0];raw=raw.replace(b'END:VCALENDAR',event+b'END:VCALENDAR')
  href=self.href();path=href+uuid.uuid4().hex+'.ics';self.assertEqual(self.request('PUT',path,raw)[0],201)
  body='<C:calendar-multiget xmlns:C="'+C+'" xmlns:D="DAV:"><D:prop><C:calendar-data><C:limit-recurrence-set start="20261225T000000Z" end="20261226T000000Z"/></C:calendar-data></D:prop><D:href>'+path+'</D:href></C:calendar-multiget>';status,_,data=self.request('REPORT',href,body);self.assertEqual(status,207);text=xml(data).find('.//{'+C+'}calendar-data').text;self.assertEqual(text.count('BEGIN:VEVENT'),3);self.assertIn('RRULE:FREQ=DAILY;COUNT=10',text);self.assertIn('SUMMARY:Range shift',text);self.assertIn('SUMMARY:Moved exception',text);self.assertNotIn('SUMMARY:Unrelated exception',text);self.assertEqual(self.request('GET',path)[2],raw)
 def test_27_shared_preferences_survive_portable_backup(self):
  collection=self.collections[0]['calendar'];r=subprocess.run([CONFIG.binary,'dav-grant',self.accounts[0][0],collection['id'],self.accounts[1][0],'read'],input=self.accounts[0][1],env=self.env,text=True,capture_output=True);self.assertEqual(r.returncode,0)
  body='<D:propertyupdate xmlns:D="DAV:" xmlns:I="http://apple.com/ns/ical/"><D:set><D:prop><I:calendar-color>#012345FF</I:calendar-color></D:prop></D:set></D:propertyupdate>';self.assertEqual(self.request('PROPPATCH',collection['href'],body,account=1)[0],207)
  snapshot=self.root/'preferences-backup';restored=self.root/'preferences-restored'
  for args in [[CONFIG.binary,'backup',str(snapshot)],[CONFIG.binary,'verify-backup',str(snapshot)],[CONFIG.binary,'restore-filesystem',str(snapshot),str(restored)]]:
   r=subprocess.run(args,env=self.env,capture_output=True,text=True);self.assertEqual(r.returncode,0,r.stderr)
  with closing(sqlite3.connect(self.root/'data/metadata.sqlite')) as original,closing(sqlite3.connect(restored/'metadata.sqlite')) as recovered:
   before=original.execute('select * from dav_grants order by collection,principal').fetchall();after=recovered.execute('select * from dav_grants order by collection,principal').fetchall();self.assertEqual(before,after);self.assertIn('#012345FF',repr(after))
 def test_28_month_end_leap_day_and_last_weekday_expansion(self):
  import re
  cases=[('monthly-31','20270131','FREQ=MONTHLY;COUNT=4',['20270131','20270331','20270531','20270731'],'20270101T000000Z','20270801T000000Z'),('leap-day','20240229','FREQ=YEARLY;COUNT=3',['20240229','20280229','20320229'],'20240101T000000Z','20370101T000000Z'),('leap-day-explicit','20240229','FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=29;COUNT=3',['20240229','20280229','20320229'],'20240101T000000Z','20370101T000000Z'),('last-weekday','20261231','FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1;COUNT=4',['20261231','20270129','20270226','20270331'],'20261201T000000Z','20270401T000000Z')]
  for label,start,rule,expected,lower,upper in cases:
   with self.subTest(rule=label):
    href=self.href();uid=uuid.uuid4().hex;path=href+uid+'.ics';raw=self.event(uid=uid,extra='RRULE:'+rule+'\r\n').replace(b'DTSTART:20261218T100000Z',('DTSTART:'+start+'T090000Z').encode()).replace(b'DTEND:20261218T110000Z',('DTEND:'+start+'T100000Z').encode())
    self.assertEqual(self.request('PUT',path,raw)[0],201)
    body='<C:calendar-multiget xmlns:C="'+C+'" xmlns:D="DAV:"><D:prop><C:calendar-data><C:expand start="'+lower+'" end="'+upper+'"/></C:calendar-data></D:prop><D:href>'+path+'</D:href></C:calendar-multiget>';status,_,data=self.request('REPORT',href,body);self.assertEqual(status,207);text=xml(data).find('.//{'+C+'}calendar-data').text
    self.assertEqual(sorted(re.findall(r'^DTSTART:(\d{8})T090000Z$',text,re.M)),expected)
    for day in expected:
     body='<C:calendar-query xmlns:C="'+C+'" xmlns:D="DAV:">'+query_props('D:getetag')+'<C:filter><C:comp-filter name="VCALENDAR"><C:comp-filter name="VEVENT"><C:time-range start="'+day+'T090000Z" end="'+day+'T100000Z"/><C:prop-filter name="UID"><C:text-match>'+uid+'</C:text-match></C:prop-filter></C:comp-filter></C:comp-filter></C:filter></C:calendar-query>';status,_,data=self.request('REPORT',href,body);self.assertEqual(status,207);self.assertEqual([r.find('{DAV:}href').text for r in xml(data)],[path])
    missing={'monthly-31':['20270228','20270831'],'leap-day':['20250301','20260301','20360229'],'leap-day-explicit':['20250301','20260301','20360229'],'last-weekday':['20270131','20270430']}[label]
    for day in missing:
     body='<C:calendar-query xmlns:C="'+C+'" xmlns:D="DAV:">'+query_props('D:getetag')+'<C:filter><C:comp-filter name="VCALENDAR"><C:comp-filter name="VEVENT"><C:time-range start="'+day+'T090000Z" end="'+day+'T100000Z"/><C:prop-filter name="UID"><C:text-match>'+uid+'</C:text-match></C:prop-filter></C:comp-filter></C:comp-filter></C:filter></C:calendar-query>';status,_,data=self.request('REPORT',href,body);self.assertEqual(status,207);self.assertEqual(list(xml(data)),[])
    self.assertEqual(self.request('GET',path)[2],raw)
 def test_29_negotiated_contact_edits_keep_canonical_etag_conflicts(self):
  href=self.href('addressbook');uid=uuid.uuid4().hex;path=href+uid+'.vcf';photo=base64.b64encode((Path(__file__).parent/'fixtures/dav/contact-photo.png').read_bytes()).decode()
  raw=('BEGIN:VCARD\r\nVERSION:4.0\r\nUID:'+uid+'\r\nFN:Negotiated Conflict QA\r\nN:QA;Conflict;;;\r\nitem1.TEL;VALUE=uri;PREF=1:tel:+15550100301\r\nitem1.X-ABLabel:QA Desk\r\nANNIVERSARY:20200229\r\nPHOTO:data:image/png;base64,'+photo+'\r\nNOTE:Original note\r\nX-QA-KEEP:preserved\r\nEND:VCARD\r\n').encode();status,h,_=self.request('PUT',path,raw);self.assertEqual(status,201);etag=h['etag']
  def fetch(version):
   body='<A:addressbook-multiget xmlns:A="'+A+'" xmlns:D="DAV:"><D:prop><D:getetag/><A:address-data version="'+version+'"/></D:prop><D:href>'+path+'</D:href></A:addressbook-multiget>';status,_,data=self.request('REPORT',href,body);self.assertEqual(status,207);tree=xml(data);return tree.find('.//{DAV:}getetag').text,tree.find('.//{'+A+'}address-data').text.replace('\n','\r\n').encode()
  etag3,card3=fetch('3.0');etag4,card4=fetch('4.0');self.assertEqual(etag3,etag);self.assertEqual(etag4,etag);self.assertEqual(card4,raw);self.assertIn(b'X-ABDATE;VALUE=DATE:2020-02-29',card3);self.assertNotIn(b'X-ANNIVERSARY:',card3);self.assertIn(b'ITEM1.X-ABLABEL:QA Desk',card3)
  first=card3.replace(b'NOTE:Original note',b'NOTE:First native-style edit');status,h,_=self.request('PUT',path,first,headers={'If-Match':etag3});self.assertEqual(status,204);winner=h['etag'];self.assertNotEqual(winner,etag)
  stale=card4.replace(b'+15550100301',b'+15550100399');self.assertEqual(self.request('PUT',path,stale,headers={'If-Match':etag4})[0],412);self.assertEqual(self.request('DELETE',path,headers={'If-Match':etag4})[0],412);self.assertEqual(self.request('GET',path)[2],first)
  fresh,converted=fetch('4.0');self.assertEqual(fresh,winner);self.assertIn(b'ANNIVERSARY:20200229',converted);self.assertIn(b'ITEM1.X-ABLABEL:QA Desk',converted);self.assertIn(b'X-QA-KEEP:preserved',converted);self.assertIn(('data:image/png;base64,'+photo).encode(),converted.replace(b'\r\n ',b''))
  merged=converted.replace(b'+15550100301',b'+15550100399');self.assertEqual(self.request('PUT',path,merged,headers={'If-Match':fresh})[0],204);self.assertEqual(self.request('GET',path)[2],merged);self.assertIn(b'NOTE:First native-style edit',merged);self.assertIn(b'+15550100399',merged)
 def test_30_apple_anniversary_aliases_preserve_custom_groups_and_identity(self):
  href=self.href('addressbook');C3='3.0';C4='4.0'
  for value,expected in [('20200229','2020-02-29'),('--0229','1604-02-29')]:
   with self.subTest(anniversary=value):
    uid=uuid.uuid4().hex;path=href+uid+'.vcf';raw=('BEGIN:VCARD\r\nVERSION:4.0\r\nUID:'+uid+'\r\nFN:Date Label QA\r\nitem1.TEL;VALUE=uri:tel:+15550100401\r\nitem1.X-ABLabel:担当 — QA\r\nitem2.EMAIL:label-qa@dav.test\r\nitem2.X-ABLabel:Project QA\r\nANNIVERSARY:'+value+'\r\nitem8.X-ABDATE:2021-12-31\r\nitem8.X-ABLabel:Launch Day\r\nX-KEEP:date-label-preserved\r\nEND:VCARD\r\n').encode();status,h,_=self.request('PUT',path,raw);self.assertEqual(status,201);etag=h['etag']
    def fetch(version):
     body='<A:addressbook-multiget xmlns:A="'+A+'" xmlns:D="DAV:"><D:prop><D:getetag/><A:address-data version="'+version+'"/></D:prop><D:href>'+path+'</D:href></A:addressbook-multiget>';status,_,data=self.request('REPORT',href,body);self.assertEqual(status,207);tree=xml(data);self.assertEqual(tree.find('.//{DAV:}getetag').text,etag);return tree.find('.//{'+A+'}address-data').text.replace('\n','\r\n').encode()
    converted=fetch(C3);self.assertIn(('ITEM3.X-ABDATE;'+('X-APPLE-OMIT-YEAR=1604;' if value.startswith('--') else '')+'VALUE=DATE:'+expected).encode(),converted);self.assertIn(b'ITEM3.X-ABLABEL:_$!<Anniversary>!$_',converted);self.assertIn('ITEM1.X-ABLABEL:担当 — QA'.encode(),converted);self.assertIn(b'ITEM2.X-ABLABEL:Project QA',converted);self.assertIn(b'ITEM8.X-ABLABEL:Launch Day',converted);self.assertEqual(self.request('GET',path)[2],raw)
    edited_date,edited_value=('2016-02-29','20160229') if not value.startswith('--') else ('1604-02-28','--0228');changed=converted.replace(b'Date Label QA',b'Date Label QA edited').replace(expected.encode(),edited_date.encode());self.assertNotIn(b'X-ANNIVERSARY:',converted);status,h,_=self.request('PUT',path,changed,headers={'If-Match':etag});self.assertEqual(status,204);etag=h['etag'];again=fetch(C4);self.assertEqual(again.count(('ANNIVERSARY:'+edited_value).encode()),1);self.assertNotIn(('ANNIVERSARY:'+value).encode(),again);self.assertNotIn(b'ITEM3.X-ABDATE',again);self.assertNotIn(b'ITEM3.X-ABLABEL',again);self.assertIn(b'ITEM8.X-ABDATE:2021-12-31',again);self.assertIn('ITEM1.X-ABLABEL:担当 — QA'.encode(),again);self.assertIn(b'X-KEEP:date-label-preserved',again);self.assertEqual(self.request('GET',path)[2],changed)
  uid=uuid.uuid4().hex;path=href+uid+'.vcf';raw=('BEGIN:VCARD\r\nVERSION:3.0\r\nUID:'+uid+'\r\nFN:Apple Date Native Shape\r\nitem4.X-ABDATE;X-APPLE-OMIT-YEAR=1604:1604-02-29\r\nitem4.X-ABLabel:_$!<Anniversary>!$_\r\nitem5.X-ABDATE:2023-07-14\r\nitem5.X-ABLabel:Custom Date\r\nEND:VCARD\r\n').encode();self.assertEqual(self.request('PUT',path,raw)[0],201);body='<A:addressbook-multiget xmlns:A="'+A+'" xmlns:D="DAV:"><D:prop><A:address-data version="4.0"/></D:prop><D:href>'+path+'</D:href></A:addressbook-multiget>';status,_,data=self.request('REPORT',href,body);self.assertEqual(status,207);text=xml(data).find('.//{'+A+'}address-data').text;self.assertIn('ITEM4.ANNIVERSARY:--0229',text);self.assertNotIn('ITEM4.X-ABLABEL',text);self.assertIn('ITEM5.X-ABLABEL:Custom Date',text);self.assertEqual(self.request('GET',path)[2],raw)
 def test_31_contact_date_sentinel_must_match_year(self):
  href=self.href('addressbook')
  for year,expected in [('1604','--0229'),('2020','20200229')]:
   for prop in ['BDAY','X-ANNIVERSARY']:
    with self.subTest(year=year,prop=prop):
     uid=uuid.uuid4().hex;path=href+uid+'.vcf';raw=('BEGIN:VCARD\r\nVERSION:3.0\r\nUID:'+uid+'\r\nFN:Omit Year QA\r\n'+prop+';X-APPLE-OMIT-YEAR=1604:'+year+'-02-29\r\nEND:VCARD\r\n').encode();self.assertEqual(self.request('PUT',path,raw)[0],201);body='<A:addressbook-multiget xmlns:A="'+A+'" xmlns:D="DAV:"><D:prop><A:address-data version="4.0"/></D:prop><D:href>'+path+'</D:href></A:addressbook-multiget>';status,_,data=self.request('REPORT',href,body);self.assertEqual(status,207);text=xml(data).find('.//{'+A+'}address-data').text;self.assertIn(prop.replace('X-','')+':'+expected,text);self.assertNotIn('X-APPLE-OMIT-YEAR',text);self.assertEqual(self.request('GET',path)[2],raw)
 def test_32_vcard3_anniversary_report_adds_alias_without_rewriting_get(self):
  href=self.href('addressbook')
  for prop in ['ANNIVERSARY','X-ANNIVERSARY']:
   with self.subTest(property=prop):
    uid=uuid.uuid4().hex;path=href+uid+'.vcf';raw=('BEGIN:VCARD\r\nVERSION:3.0\r\nUID:'+uid+'\r\nFN:Native Legacy Date QA\r\n'+prop+';VALUE=DATE:2024-02-29\r\nitem1.TEL:+15550100401\r\nitem1.X-ABLABEL:QA Phone\r\nEND:VCARD\r\n').encode();status,h,_=self.request('PUT',path,raw);self.assertEqual(status,201);etag=h['etag'];body='<A:addressbook-multiget xmlns:A="'+A+'" xmlns:D="DAV:"><D:prop><D:getetag/><A:address-data/></D:prop><D:href>'+path+'</D:href></A:addressbook-multiget>';status,_,data=self.request('REPORT',href,body);self.assertEqual(status,207);tree=xml(data);text=tree.find('.//{'+A+'}address-data').text;self.assertEqual(tree.find('.//{DAV:}getetag').text,etag);self.assertIn(prop+';VALUE=DATE:2024-02-29',text);self.assertIn('ITEM2.X-ABDATE;VALUE=DATE:2024-02-29',text);self.assertIn('ITEM2.X-ABLABEL:_$!<Anniversary>!$_',text);self.assertIn('ITEM1.X-ABLABEL:QA Phone',text);self.assertEqual(self.request('GET',path)[2],raw)
 def test_33_conflicting_legacy_anniversary_aliases_are_not_silently_chosen(self):
  href=self.href('addressbook');uid=uuid.uuid4().hex;path=href+uid+'.vcf';raw=('BEGIN:VCARD\r\nVERSION:3.0\r\nUID:'+uid+'\r\nFN:Ambiguous Legacy Anniversary\r\nX-ANNIVERSARY:2020-02-29\r\nitem1.X-ABDATE:2016-02-29\r\nitem1.X-ABLabel:_$!<Anniversary>!$_\r\nEND:VCARD\r\n').encode();status,h,_=self.request('PUT',path,raw);self.assertEqual(status,201);etag=h['etag'];body='<A:addressbook-multiget xmlns:A="'+A+'" xmlns:D="DAV:"><D:prop><A:address-data version="4.0"/></D:prop><D:href>'+path+'</D:href></A:addressbook-multiget>';self.assertEqual(self.request('REPORT',href,body)[0],403);status,_,data=self.request('REPORT',href,body.replace('version="4.0"','version="3.0"'));self.assertEqual(status,207);legacy=xml(data).find('.//{'+A+'}address-data').text;self.assertEqual(legacy.count('X-ABDATE:'),1);self.assertIn('X-ABDATE:2016-02-29',legacy);self.assertIn('X-ANNIVERSARY:2020-02-29',legacy);status,h,stored=self.request('GET',path);self.assertEqual(status,200);self.assertEqual(h['etag'],etag);self.assertEqual(stored,raw)

if __name__=='__main__':
 parser=argparse.ArgumentParser();
 for key in ['binary','cert','key','ca']:parser.add_argument('--'+key,required=True)
 parser.add_argument('--s3-profile');CONFIG,rest=parser.parse_known_args();unittest.main(argv=[__file__]+rest,verbosity=2)
