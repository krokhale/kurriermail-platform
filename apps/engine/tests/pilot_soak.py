"""Representative local pilot exercise. Independent TLS clients, never native GUI proof."""
import argparse,base64,datetime,hashlib,http.client,json,os,shutil,signal,smtplib,socket,sqlite3,ssl,subprocess,sys,time,traceback,uuid
from contextlib import closing
from email.message import EmailMessage
from email.policy import SMTP
from pathlib import Path
import protocol
from collections import Counter
from smtp_proxy import TLSProxy


def sha(path):return hashlib.sha256(Path(path).read_bytes()).hexdigest()

class Pilot:
    def __init__(self,args):
        self.a=args;self.report=Path(args.report);self.report.parent.mkdir(parents=True,exist_ok=True)
        fd=os.open(self.report,os.O_CREAT|os.O_EXCL|os.O_WRONLY,0o600);os.close(fd)
        self.root=Path(__file__).resolve().parent.parent;self.started=time.monotonic();self.clients=[];self.repairs=[];self.ready=False;self.phase='setup';self.clone=None;self.wire=None
        self.r={'status':'starting','native_ui_test':False,'workload':'three shared-mailbox IMAP sessions, SMTP, CalDAV and CardDAV in one engine process','backend':'s3' if args.s3_profile else 'filesystem','requested_workload_seconds':args.seconds,'interval_seconds':args.interval,'seed_messages':args.seed_messages,'attachment_bytes':args.attachment_bytes,'idle_renew_seconds':args.idle_renew_seconds,'restart_after_seconds':args.restart_after_seconds,'binary_sha256':sha(args.binary),'runtime_source_sha256':{str(p.relative_to(self.root)):sha(p) for p in sorted((self.root/'src').glob('*.rs'))},'harness_sha256':{n:sha(self.root/n) for n in ['tests/pilot_soak.py','tests/protocol.py','tests/smtp_proxy.py']},'source_git_head':subprocess.check_output(['git','rev-parse','HEAD'],cwd=self.root,text=True).strip(),'cycles':0,'accepted_transactions':0,'lost_success_replies':0,'operator_repairs':0,'operator_repeat_noops':0,'exact_mail_fetches':0,'dav_operations':0,'storage_outages_recovered':0,'mailbox_races':0,'hard_restarts':0,'long_idle_renewals':0,'restore_drills':0,'peak_engine_rss_kib':0,'peak_engine_fds':0,'real_25_minute_idle':False,'resource_guard_rss_kib':512*1024,'resource_guard_fds':256}
        self.save()
    def save(self):
        self.r['total_elapsed_seconds']=round(time.monotonic()-self.started,3)
        if hasattr(self,'work_started'):self.r['workload_elapsed_seconds']=round(time.monotonic()-self.work_started,3)
        self.report.write_text(json.dumps(self.r,indent=2))
    def connect(self,account=0,env=None,track=True):
        p=int((env or protocol.Protocol.env)['MAIL_ENGINE_IMAP_ADDR'].rsplit(':',1)[1]);c=protocol.imaplib.IMAP4_SSL('localhost',p,ssl_context=protocol.Protocol.ctx,timeout=10);c.login(*protocol.Protocol.accounts[account])
        if track:self.clients.append(c)
        return c
    def cli(self,*args,env=None,account=0):
        r=subprocess.run([self.a.binary,*args],env=env or protocol.Protocol.env,input=protocol.Protocol.accounts[account][1]+'\n',text=True,capture_output=True,timeout=120)
        assert r.returncode==0,'owned command failed: '+args[0]
        return r.stdout
    def mail(self,label,attachment=False):
        m=EmailMessage(policy=SMTP);m['From']=protocol.Protocol.accounts[0][0];m['To']=protocol.Protocol.accounts[1][0];m['Subject']='Pilot '+label;m['Date']=datetime.datetime.now(datetime.timezone.utc);m['Message-ID']='<'+uuid.uuid4().hex+'@pilot.test>';m.set_content('Synthetic pilot '+label+'. Unicode: café 日本語.\n.second line\n')
        if attachment:m.add_attachment((bytes(range(256))*((self.a.attachment_bytes+255)//256))[:self.a.attachment_bytes],maintype='application',subtype='octet-stream',filename='café-旅行.bin')
        return m.as_bytes()
    def append(self,c,folder,raw,flags=None):
        assert c.append(folder,flags,None,raw)[0]=='OK';response=c.response('APPENDUID')[1][0].split();return int(response[1])
    def fetch(self,c,folder,uid,raw):
        assert c.select(folder)[0]=='OK';status,rows=c.uid('FETCH',str(uid),'(BODY.PEEK[])');assert status=='OK' and next(x[1] for x in rows if isinstance(x,tuple))==raw;self.r['exact_mail_fetches']+=1
    def idle_start(self,c):
        tag=c._new_tag();c.send(tag+b' IDLE\r\n');assert c.readline().startswith(b'+');return tag
    def idle_end(self,c,tag):
        c.send(b'DONE\r\n')
        for _ in range(256):
            if c.readline().startswith(tag+b' OK'):c.tagged_commands.pop(tag,None);return
        raise AssertionError('IDLE did not complete')
    def dav(self,method,path,body=b'',headers=None,account=0,env=None):
        env=env or protocol.Protocol.env;port=int(env['MAIL_ENGINE_DAV_ADDR'].rsplit(':',1)[1]);h=dict(headers or {});h['Authorization']='Basic '+base64.b64encode(':'.join(protocol.Protocol.accounts[account]).encode()).decode()
        if isinstance(body,str):body=body.encode()
        c=http.client.HTTPSConnection('localhost',port,context=protocol.Protocol.ctx,timeout=10)
        try:c.request(method,path,body=body,headers=h);r=c.getresponse();data=r.read();self.r['dav_operations']+=1;return r.status,dict(r.getheaders()),data
        finally:c.close()
    def event(self,cycle):
        return ('BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Pilot//EN\r\nBEGIN:VEVENT\r\nUID:pilot-recurring\r\nDTSTAMP:20261218T000000Z\r\nDTSTART:20261218T100000Z\r\nDTEND:20261218T110000Z\r\nRRULE:FREQ=DAILY;COUNT=4\r\nEXDATE:20261219T100000Z\r\nSUMMARY:Pilot '+str(cycle)+' café 日本語\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n').encode()
    def card(self,cycle):
        return ('BEGIN:VCARD\r\nVERSION:4.0\r\nUID:pilot-contact\r\nFN:Pilot café 日本語 '+str(cycle)+'\r\nN:Example;Pilot;;;\r\nBDAY:--0229\r\nTEL;TYPE=work:tel:+15550101234\r\nNOTE:Cycle '+str(cycle)+'\r\nEND:VCARD\r\n').encode()
    def setup(self):
        protocol.CONFIG=self.a;protocol.Protocol.setUpClass();self.ready=True;self.p=protocol.Protocol
        collections={x.split()[0]:x.split()[2] for x in self.cli('dav-init',self.p.accounts[0][0]).splitlines()};self.cal=collections['calendar'];self.book=collections['addressbook'];self.anchor=self.cal+'pilot.ics';self.contact=self.book+'pilot.vcf'
        self.dav_bytes={self.anchor:self.event(0),self.contact:self.card(0)}
        self.etags={}
        for href,body in self.dav_bytes.items():
            status,h,_=self.dav('PUT',href,body,{'If-None-Match':'*'});assert status==201;self.etags[href]=next(v for k,v in h.items() if k.lower()=='etag')
        assert self.dav('GET',self.anchor,account=1)[0]==404
        self.writer=self.connect();self.expected={};self.archive={};self.flags={};self.archive_flags={}
        assert self.writer.create('PilotArchive')[0]=='OK'
        for i in range(self.a.seed_messages):
            raw=self.mail('seed '+str(i));flags=r'(\Seen)' if i%10 else None;uid=self.append(self.writer,'INBOX',raw,flags);self.expected[uid]=raw;self.flags[uid]=set(['\\Seen']) if flags else set()
        raw=self.mail('large attachment',True);self.large_uid=self.append(self.writer,'INBOX',raw);self.expected[self.large_uid]=raw;self.flags[self.large_uid]=set()
        self.reader=self.connect();self.reader.select('INBOX');self.lagger=self.connect();self.lagger.select('INBOX');self.stranger=self.connect(1);assert self.stranger.select('PilotArchive')[0]=='NO'
        self.long_idle=self.connect(1);self.long_idle.select('INBOX');self.long_tag=self.idle_start(self.long_idle);self.idle_since=time.monotonic()
        self.writer.select('INBOX');self.validity=self.writer.response('UIDVALIDITY')[1][0]
        self.fetch(self.reader,'INBOX',self.large_uid,raw)
        self.wire=TLSProxy(0,self.p.smtp_port,self.a.cert,self.a.key,self.a.ca);self.wire.__enter__();self.work_started=time.monotonic();self.r['status']='running';self.save()
    def resource_sample(self):
        pid=self.p.server.pid;r=subprocess.run(['ps','-p',str(pid),'-o','rss='],capture_output=True,text=True);assert r.returncode==0;rss=int(r.stdout.strip());self.r['peak_engine_rss_kib']=max(rss,self.r['peak_engine_rss_kib']);assert rss<=self.r['resource_guard_rss_kib']
        fdpath=Path('/proc')/str(pid)/'fd';fds=None
        if fdpath.is_dir():fds=len(list(fdpath.iterdir()))
        else:
            command=shutil.which('lsof') or ('/usr/sbin/lsof' if Path('/usr/sbin/lsof').is_file() else None)
            if command:
                r=subprocess.run([command,'-a','-p',str(pid),'-F','f'],capture_output=True,text=True);assert r.returncode==0;fds=sum(x.startswith('f') and x[1:].isdigit() for x in r.stdout.splitlines())
        if fds is not None:self.r['peak_engine_fds']=max(fds,self.r['peak_engine_fds']);assert fds<=self.r['resource_guard_fds']
    def snapshot_fingerprints(self,data):
        with closing(sqlite3.connect('file:'+str(Path(data)/'metadata.sqlite')+'?mode=ro',uri=True)) as db:
            tables=[x[0] for x in db.execute("SELECT name FROM sqlite_master WHERE type='table'")];result={}
            for table in tables:
                assert table.replace('_','').isalnum()
                if table=='storage_configuration':continue
                rows=db.execute('SELECT * FROM '+table).fetchall();result[table]=hashlib.sha256(json.dumps(sorted(rows,key=repr),ensure_ascii=True).encode()).hexdigest()
            return result
    def repair(self,receipt,uid,raw,env=None):
        g=['recover-submission',self.p.accounts[0][0],receipt,'--retire-draft','Drafts',str(self.draft_validity),str(uid),hashlib.sha256(raw).hexdigest()];preview=json.loads(self.cli(*g,env=env));assert preview['status']=='preview';report=json.loads(self.cli(*g,'--apply',env=env));assert report['status']=='applied';again=json.loads(self.cli(*g,'--apply',env=env));assert again['status']=='already_recovered' and again['sent']==report['sent'];self.repairs.append(g);self.r['operator_repairs']+=1;self.r['operator_repeat_noops']+=1
        self.fetch(self.writer,'Sent',report['sent']['uid'],raw);self.fetch(self.writer,'Trash',report['retired_draft']['trash']['uid'],raw);self.writer.select('INBOX')
    def send_case(self,cycle):
        raw=self.mail('send '+str(cycle));uid=self.append(self.writer,'Drafts',raw,r'(\Draft)');self.writer.select('Drafts');self.draft_validity=int(self.writer.response('UIDVALIDITY')[1][0]);self.writer.select('INBOX');lost=cycle%6==0
        self.wire.drop_next_success=lost
        try:
            with smtplib.SMTP_SSL('localhost',self.wire.server_address[1],context=self.p.ctx,timeout=10) as smtp:smtp.login(*self.p.accounts[0]);smtp.sendmail(self.p.accounts[0][0],[self.p.accounts[1][0]],raw)
            assert not lost
        except smtplib.SMTPServerDisconnected:assert lost
        rows=[x for x in self.wire.records if x['command']=='DATA'];record=rows[-1];assert record['status']=='250' and record['relayed'] != lost;receipt=record['receipt'];self.r['accepted_transactions']+=1
        if lost:
            self.r['lost_success_replies']+=1;self.repair(receipt,uid,raw)
        else:
            self.append(self.writer,'Sent',raw,r'(\Seen)');self.writer.select('Drafts');self.writer.uid('STORE',str(uid),'+FLAGS.SILENT',r'(\Deleted)');self.writer.uid('EXPUNGE',str(uid));self.writer.select('INBOX')
    def dav_case(self,cycle):
        for href,body in [(self.anchor,self.event(cycle)),(self.contact,self.card(cycle))]:
            status,h,_=self.dav('PUT',href,body,{'If-Match':self.etags[href]});assert status==204;self.etags[href]=next(v for k,v in h.items() if k.lower()=='etag');self.dav_bytes[href]=body
            assert self.dav('PUT',href,body,{'If-Match':'"stale-pilot"'})[0]==412;assert self.dav('GET',href)[2]==body
        href=self.cal+'deleted-'+str(cycle)+'.ics';raw=self.event(cycle).replace(b'UID:pilot-recurring',('UID:pilot-deleted-'+str(cycle)).encode());assert self.dav('PUT',href,raw,{'If-None-Match':'*'})[0]==201;assert self.dav('DELETE',href)[0]==204;assert self.dav('GET',href)[0]==404
        if cycle%10==0:
            body='<C:calendar-multiget xmlns:C="urn:ietf:params:xml:ns:caldav" xmlns:D="DAV:"><D:prop><C:calendar-data><C:expand start="20261218T000000Z" end="20261222T000000Z"/></C:calendar-data></D:prop><D:href>'+self.anchor+'</D:href></C:calendar-multiget>';status,_,data=self.dav('REPORT',self.cal,body);assert status==207 and data.count(b'BEGIN:VEVENT')==3
    def race(self,uid,raw):
        before_uid=min(self.expected);self.lagger.select('INBOX');status,_=self.writer.uid('MOVE',str(uid),'PilotArchive');assert status=='OK';parts=self.writer.response('COPYUID')[1][0].split();dest=int(parts[2]);self.archive[dest]=raw;self.archive_flags[dest]=set(self.flags[uid]);del self.expected[uid];del self.flags[uid]
        assert self.lagger.uid('STORE',str(uid),'+FLAGS.SILENT',r'(\Flagged)')[0]=='OK';self.lagger.select('INBOX');self.writer.select('INBOX');rows=self.writer.uid('FETCH',str(before_uid),'(FLAGS)')[1];wire=b' '.join(x for x in rows if isinstance(x,bytes));assert (b'\\Flagged' in wire)==('\\Flagged' in self.flags[before_uid]);self.fetch(self.writer,'PilotArchive',dest,raw);self.writer.select('INBOX');self.r['mailbox_races']+=1
    def restore_drill(self,label):
        self.phase='restore_'+label;drill_started=time.monotonic();before=self.snapshot_fingerprints(self.p.data);snapshot=Path(self.p.temp.name)/('snapshot-'+label);restored=Path(self.p.temp.name)/('restored-'+label)
        self.cli('backup',str(snapshot));verified=self.cli('verify-backup',str(snapshot));self.cli('restore-filesystem',str(snapshot),str(restored));assert self.snapshot_fingerprints(restored)==before
        env=dict(self.p.env,MAIL_ENGINE_DATA=str(restored),MAIL_ENGINE_BLOB_BACKEND='filesystem',MAIL_ENGINE_IMAP_ADDR='127.0.0.1:'+str(protocol.port()),MAIL_ENGINE_SMTP_ADDR='127.0.0.1:'+str(protocol.port()),MAIL_ENGINE_DAV_ADDR='127.0.0.1:'+str(protocol.port()));env.pop('MAIL_ENGINE_S3_CONFIG',None)
        for args in self.repairs:assert json.loads(self.cli(*args,'--apply',env=env))['status']=='already_recovered';self.r['operator_repeat_noops']+=1
        assert self.snapshot_fingerprints(restored)==before
        with open(Path(self.p.temp.name)/('clone-'+label+'.log'),'ab') as log:self.clone=subprocess.Popen([self.a.binary,'serve'],env=env,stdin=subprocess.DEVNULL,stdout=log,stderr=log)
        try:
            deadline=time.monotonic()+10
            while True:
                assert self.clone.poll() is None
                try:c=self.connect(env=env,track=False);break
                except OSError:assert time.monotonic()<deadline;time.sleep(.05)
            try:
                assert c.select('INBOX')[0]=='OK';assert c.response('UIDVALIDITY')[1][0]==self.validity
                for uid in sorted({min(self.expected),max(self.expected),self.large_uid}):self.fetch(c,'INBOX',uid,self.expected[uid])
                assert c.select('Drafts')[1]==[b'0']
            finally:self.p.safe_logout(c)
            for href,raw in self.dav_bytes.items():assert self.dav('GET',href,env=env)[2]==raw
            assert self.dav('GET',self.anchor,account=1,env=env)[0]==404
            with smtplib.SMTP_SSL('localhost',int(env['MAIL_ENGINE_SMTP_ADDR'].rsplit(':',1)[1]),context=self.p.ctx,timeout=10) as smtp:smtp.login(*self.p.accounts[0]);assert smtp.noop()[0]==250
        finally:
            self.clone.terminate();self.clone.wait(timeout=10);self.clone=None
        self.r['restore_drills']+=1
        self.r.setdefault('restore_drill_details',[]).append({'label':label,'seconds':round(time.monotonic()-drill_started,3),'objects_verified':int(verified.rsplit(':',1)[1].strip()),'all_metadata_fingerprints_equal':True,'restored_tls_imap_smtp_dav_verified':True})
    def restart(self):
        self.phase='hard_restart';restart_started=time.monotonic();self.idle_end(self.long_idle,self.long_tag);self.long_tag=None
        for c in self.clients:self.p.safe_logout(c)
        self.clients=[];self.p.stop(kill=True);self.p.start();self.writer=self.connect();self.r['restart_authenticated_ready_seconds']=round(time.monotonic()-restart_started,3);self.reader=self.connect();self.lagger=self.connect();self.stranger=self.connect(1)
        for c in [self.writer,self.reader,self.lagger]:assert c.select('INBOX')[0]=='OK';assert c.response('UIDVALIDITY')[1][0]==self.validity
        for uid in sorted({min(self.expected),max(self.expected),self.large_uid}):self.fetch(self.reader,'INBOX',uid,self.expected[uid])
        for g in self.repairs:assert json.loads(self.cli(*g,'--apply'))['status']=='already_recovered';self.r['operator_repeat_noops']+=1
        self.long_idle=self.connect(1);self.long_idle.select('INBOX');self.long_tag=self.idle_start(self.long_idle);self.idle_since=time.monotonic();self.r['hard_restarts']+=1;self.r['restart_verification_seconds']=round(time.monotonic()-restart_started,3)
    def run(self):
        try:
            self.setup();deadline=self.work_started+self.a.seconds;next_notice=self.work_started+60;mid_drill=False
            while time.monotonic()<deadline:
                cycle=self.r['cycles']+1;self.phase='idle_append';self.reader.select('INBOX');tag=self.idle_start(self.reader);time.sleep(min(self.a.interval,max(0,deadline-time.monotonic())));raw=self.mail('cycle '+str(cycle));uid=self.append(self.writer,'INBOX',raw);self.expected[uid]=raw;self.flags[uid]=set();self.idle_end(self.reader,tag);self.fetch(self.reader,'INBOX',uid,raw);self.writer.select('INBOX')
                self.phase='flags_and_isolation';assert self.writer.uid('STORE',str(uid),'+FLAGS.SILENT',r'(\Flagged)')[0]=='OK';self.flags[uid].add('\\Flagged');assert self.stranger.select('PilotArchive')[0]=='NO'
                self.dav_case(cycle)
                if cycle%3==0:self.phase='smtp_and_recovery';self.send_case(cycle)
                if cycle%5==0:self.phase='stale_uid_race';self.race(uid,raw)
                if self.p.proxy and cycle%7==0:
                    self.phase='storage_outage';self.p.proxy.available=False
                    try:assert self.writer.append('INBOX',None,None,self.mail('rejected'))[0]=='NO'
                    finally:self.p.proxy.available=True
                    self.r['storage_outages_recovered']+=1
                if time.monotonic()-self.idle_since>=self.a.idle_renew_seconds:
                    elapsed=time.monotonic()-self.idle_since;self.idle_end(self.long_idle,self.long_tag);self.long_tag=self.idle_start(self.long_idle);self.idle_since=time.monotonic();self.r['long_idle_renewals']+=1;self.r.setdefault('idle_observation_seconds',[]).append(round(elapsed,3));self.r['real_25_minute_idle'] |= elapsed>=1500
                elapsed=time.monotonic()-self.work_started
                if not mid_drill and elapsed>=min(self.a.seconds/3,540):self.restore_drill('mid');mid_drill=True
                if self.r['hard_restarts']==0 and elapsed>=self.a.restart_after_seconds:self.restart()
                self.resource_sample();self.r['cycles']=cycle;self.phase='cycle_complete';self.save()
                if time.monotonic()>=next_notice:print(json.dumps({k:self.r[k] for k in ['status','workload_elapsed_seconds','cycles','accepted_transactions','lost_success_replies','restore_drills','hard_restarts','peak_engine_rss_kib','peak_engine_fds']}),flush=True);next_notice=time.monotonic()+60
            self.r['loop_elapsed_seconds']=round(time.monotonic()-self.work_started,3);self.phase='final_audit';self.writer.select('INBOX');assert self.writer.uid('SEARCH',None,'ALL')[1][0].split()==[str(k).encode() for k in sorted(self.expected)]
            for uid in sorted({min(self.expected),max(self.expected),self.large_uid}):self.fetch(self.writer,'INBOX',uid,self.expected[uid])
            with closing(sqlite3.connect(self.p.data/'metadata.sqlite')) as db:
                for folder,expected,flags in [('INBOX',self.expected,self.flags),('PilotArchive',self.archive,self.archive_flags)]:
                    rows=db.execute('SELECT m.uid,m.blob_hash,m.flags FROM messages m JOIN folders f ON f.id=m.folder JOIN mailboxes b ON b.id=f.mailbox JOIN principals p ON p.id=b.owner WHERE p.login=? AND f.name=? ORDER BY m.uid',(self.p.accounts[0][0],folder)).fetchall()
                    assert {uid:h for uid,h,_ in rows}=={uid:hashlib.sha256(raw).hexdigest() for uid,raw in expected.items()}
                    assert {uid:set(json.loads(f)) for uid,_,f in rows}==flags
                    self.r['final_'+folder.lower()+'_messages_verified']=len(rows)
                rows=db.execute('SELECT s.blob_hash,r.reply_state FROM submissions s LEFT JOIN submission_replies r ON r.submission=s.id').fetchall();assert len(rows)==self.r['accepted_transactions']
                for h,state in rows:assert state=='written' and hashlib.sha256(protocol.Protocol().blob_bytes(h)).hexdigest()==h
                sent=db.execute('SELECT m.blob_hash,m.flags FROM messages m JOIN folders f ON f.id=m.folder JOIN mailboxes b ON b.id=f.mailbox JOIN principals p ON p.id=b.owner WHERE p.login=? AND f.name=?',(self.p.accounts[0][0],'Sent')).fetchall()
                assert Counter(h for h,_ in sent)==Counter(h for h,_ in rows)
                assert all(set(json.loads(flags))=={chr(92)+'Seen'} for _,flags in sent)
                wire=[x for x in self.wire.records if x['command']=='DATA']
                assert len(wire)==len(rows) and len({x['receipt'] for x in wire})==len(rows)
                assert sum(not x['relayed'] for x in wire)==self.r['lost_success_replies']
                assert {x['receipt'] for x in wire}=={x[0] for x in db.execute('SELECT id FROM submissions')}
                self.r['final_exact_sent_copies_verified']=len(sent)
                assert db.execute("SELECT count(*) FROM messages WHERE folder=(SELECT id FROM folders WHERE name='Drafts' AND mailbox=(SELECT id FROM mailboxes WHERE owner=(SELECT id FROM principals WHERE login=?)))",(self.p.accounts[0][0],)).fetchone()[0]==0
                assert db.execute('SELECT count(*) FROM submission_recoveries').fetchone()[0]==self.r['operator_repairs']
            assert self.r['lost_success_replies']>0 and self.r['operator_repairs']==self.r['lost_success_replies'];assert self.r['hard_restarts']>=1
            if self.a.seconds>self.a.idle_renew_seconds:assert self.r['long_idle_renewals']>=1
            if self.a.seconds>=1800 and self.a.idle_renew_seconds==1500:assert self.r['real_25_minute_idle']
            self.restore_drill('final');self.phase='attribution'
            assert sha(self.a.binary)==self.r['binary_sha256']
            for group in ['runtime_source_sha256','harness_sha256']:
                for name,digest in self.r[group].items():assert sha(self.root/name)==digest
            self.r['status']='passed'
        except (Exception,KeyboardInterrupt) as error:self.r.update(status='failed',failure_phase=self.phase,error_type=type(error).__name__,locations=[{'file':Path(x.filename).name,'line':x.lineno,'function':x.name} for x in traceback.extract_tb(error.__traceback__)])
        finally:
            if self.clone and self.clone.poll() is None:self.clone.terminate();self.clone.wait(timeout=10)
            if hasattr(self,'long_tag') and self.long_tag:
                try:self.idle_end(self.long_idle,self.long_tag)
                except Exception:pass
            for c in self.clients:protocol.Protocol.safe_logout(c)
            if self.wire:self.wire.__exit__()
            if self.ready:
                try:self.p.tearDownClass();self.r['owned_disposable_resources_cleaned']=True
                except Exception as error:self.r.update(status='failed',cleanup_error_type=type(error).__name__)
            self.save();print(json.dumps(self.r),flush=True)
        return 0 if self.r['status']=='passed' else 1

if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    for k in ['binary','cert','key','ca','report']:parser.add_argument('--'+k,required=True)
    parser.add_argument('--s3-profile');parser.add_argument('--seconds',type=float,default=1800);parser.add_argument('--interval',type=float,default=15);parser.add_argument('--seed-messages',type=int,default=1000);parser.add_argument('--attachment-bytes',type=int,default=2*1024*1024);parser.add_argument('--idle-renew-seconds',type=float,default=1500);parser.add_argument('--restart-after-seconds',type=float,default=1650)
    args=parser.parse_args();assert 1<=args.seed_messages<=5000 and 256<=args.attachment_bytes<=4*1024*1024 and 1<=args.seconds<=7200 and .1<=args.interval<=60 and 1<=args.idle_renew_seconds<=1500 and 1<=args.restart_after_seconds<args.seconds
    args.binary=str(Path(args.binary).resolve());sys.exit(Pilot(args).run())
