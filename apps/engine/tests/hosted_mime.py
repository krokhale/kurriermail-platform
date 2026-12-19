"""Canonical MIME read and authorized decoded-part download journeys."""
import uuid
from urllib.parse import quote

RAW = (b'Subject: Synthetic MIME attachment\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=x\r\n\r\n'
       b'--x\r\nContent-Type: text/plain; charset=iso-8859-1\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\ncaf=E9\r\nsecond line\r\n'
       b'--x\r\nContent-Type: application/octet-stream\r\nContent-Disposition: attachment; filename*=utf-8\'\'r%C3%A9sum%C3%A9.bin\r\nContent-ID: <file@example.invalid>\r\nContent-Language: en, fr\r\nContent-Location: https://invalid.invalid/never-fetch\r\nContent-Transfer-Encoding: base64\r\n\r\nAAEC/w==\r\n'
       b'--x\r\nContent-Type: text/plain\r\nContent-Disposition: attachment; filename=note.txt\r\n\r\nAttached text\r\n--x--\r\n')
FIELDS = ['partId','blobId','size','name','type','charset','disposition','cid','language','location','subParts','headers']

class MimeCases:
    def mime_fixture(self,raw=RAW):
        tenant,people,account,_=self.fixture()
        tokens=[self.token('delegation',{'sub':p['authSubject'],'tenantId':tenant['id']}) for p in people]
        inbox=next(f['id'] for f in self.jmap(tokens[0],'Mailbox/get',{'accountId':account['id']})[1]['list'] if f['role']=='inbox')
        status,upload=self.call('POST','/jmap/upload/'+account['id'],raw=raw,token=tokens[0],extra_headers={'Content-Type':'message/rfc822'});self.assertEqual(status,201)
        imported=self.jmap(tokens[0],'Email/import',{'accountId':account['id'],'emails':{'message':{'blobId':upload['blobId'],'mailboxIds':{inbox:True}}}})[1]['created']['message']
        return tenant,people,account,tokens,inbox,imported
    def part_get(self,token,account,blob,name='attachment.bin',kind=None):
        c=self.connect()
        try:
            path='/jmap/download/'+account+'/'+blob+'/'+quote(name,safe='')
            if kind is not None:path+='?type='+quote(kind,safe='')
            c.request('GET',path,headers={'Authorization':'Bearer '+token});r=c.getresponse();return r.status,r.read(),{k.lower():v for k,v in r.getheaders()}
        finally:c.close()
    def test_68_mime_tree_parts_projection_bytes_headers_and_restart(self):
        _,_,a,tokens,_,message=self.mime_fixture()
        capability=self.call('GET','/jmap/session',token=tokens[0])[1]['capabilities']['urn:kurriermail:params:jmap:mail-preview'];self.assertEqual(capability['maxMimeBytesPerGet'],16777216);self.assertTrue(all(type(v) is bool for v in capability['features'].values()))
        args={'accountId':a['id'],'ids':[message['id']],'properties':['id','bodyStructure','attachments','textBody','bodyValues'],'bodyProperties':FIELDS,'fetchAllBodyValues':True,'maxBodyValueBytes':0}
        value=self.jmap(tokens[0],'Email/get',args)[1]['list'][0];root=value['bodyStructure'];binary=root['subParts'][1]
        self.assertIsNone(root['partId']);self.assertIsNone(root['blobId']);self.assertEqual(binary['name'],'résumé.bin');self.assertEqual(binary['size'],4);self.assertEqual(binary['cid'],'file@example.invalid');self.assertEqual(binary['charset'],None);self.assertEqual(binary['language'],['en','fr']);self.assertEqual(binary['location'],'https://invalid.invalid/never-fetch');self.assertTrue(binary['headers'])
        self.assertEqual(value['bodyValues']['1.1']['value'],'café\nsecond line');self.assertEqual(value['bodyValues']['1.3']['value'],'Attached text')
        status,body,headers=self.part_get(tokens[1],a['id'],binary['blobId'],'résumé.bin','application/octet-stream');self.assertEqual((status,body),(200,bytes([0,1,2,255])));self.assertEqual(headers['content-length'],'4');self.assertIn("filename*=UTF-8''r%C3%A9sum%C3%A9%2Ebin",headers['content-disposition']);self.assertEqual(headers['cache-control'],'no-store');self.assertEqual(headers['x-content-type-options'],'nosniff')
        text=root['subParts'][0];self.assertEqual(self.part_get(tokens[0],a['id'],text['blobId'])[1],b'caf\xe9\r\nsecond line')
        minimal=self.jmap(tokens[0],'Email/get',dict(args,bodyProperties=['type'],fetchTextBodyValues=True,fetchAllBodyValues=False))[1]['list'][0];self.assertEqual(minimal['textBody'],[{'type':'text/plain'}]);self.assertEqual(minimal['bodyValues']['1.1']['value'],'café\nsecond line');self.assertNotIn('subParts',minimal['bodyStructure'])
        reverse=self.jmap(tokens[0],'Email/get',dict(args,properties=list(reversed(args['properties']))))[1]['list'][0];self.assertEqual(reverse,value)
        self.restart_hosted('mime');self.assertEqual(self.jmap(tokens[0],'Email/get',args)[1]['list'][0],value);self.assertEqual(self.raw_download(tokens[0],a['id'],message['blobId']),(200,RAW))
    def test_69_mime_shared_read_wrong_account_revoke_delete_and_path(self):
        tenant,people,a,tokens,_,message=self.mime_fixture();part='p_'+message['id']+'_1_2'
        prefix='/v1/tenants/'+tenant['id'];other=self.put(prefix+'/accounts/other',{'displayName':'Other','active':True});self.put(prefix+'/accounts/'+other['id']+'/grants/'+people[0]['id'],{'read':True,'modify':True,'sendAsAddressIds':[]})
        self.assertEqual(self.part_get(tokens[0],other['id'],part)[0],404);self.assertEqual(self.part_get(tokens[2],a['id'],part)[0],404)
        self.put(prefix+'/accounts/'+a['id']+'/grants/'+people[1]['id'],{'read':True,'modify':False,'sendAsAddressIds':[]});self.assertEqual(self.part_get(tokens[1],a['id'],part)[0],200)
        self.put(prefix+'/accounts/'+a['id']+'/grants/'+people[1]['id'],{'read':False,'modify':False,'sendAsAddressIds':[]});self.assertEqual(self.part_get(tokens[1],a['id'],part)[0],404)
        for suffix in ['0','1_0','1_02','1_2_1','1_500','1']:
            self.assertEqual(self.part_get(tokens[0],a['id'],'p_'+message['id']+'_'+suffix)[0],404)
        self.jmap(tokens[0],'Email/set',{'accountId':a['id'],'destroy':[message['id']]});self.assertEqual(self.part_get(tokens[0],a['id'],part)[0],404)
    def test_70_mime_empty_broken_encoding_and_projection_validation(self):
        raw=RAW.replace(b'AAEC/w==',b'!!!');_,_,a,tokens,_,message=self.mime_fixture(raw)
        self.assertEqual(self.jmap(tokens[0],'Email/get',{'accountId':a['id'],'ids':[message['id']],'properties':['bodyStructure']})[1]['type'],'invalidData')
        self.assertEqual(self.part_get(tokens[0],a['id'],'p_'+message['id']+'_1_2')[0],400)
        self.assertEqual(self.raw_download(tokens[0],a['id'],message['blobId']),(200,raw))
        for fields in [['unsupported'],['partId']*101]:self.assertEqual(self.jmap(tokens[0],'Email/get',{'accountId':a['id'],'ids':[message['id']],'bodyProperties':fields})[1]['type'],'invalidArguments')
        empty=b'Content-Type: application/octet-stream\r\n\r\n';_,_,other,other_tokens,_,item=self.mime_fixture(empty);self.assertEqual(self.part_get(other_tokens[0],other['id'],'p_'+item['id']+'_1')[:2],(200,b''))
    def test_71_mime_budget_and_explicit_metadata_fast_path(self):
        raw=b'Subject: Bounded MIME batch\r\n\r\n'+b'x'*(9*1024*1024)
        _,_,a,tokens,inbox,first=self.mime_fixture(raw)
        status,upload=self.call('POST','/jmap/upload/'+a['id'],raw=raw,token=tokens[0],extra_headers={'Content-Type':'message/rfc822'});self.assertEqual(status,201)
        second=self.jmap(tokens[0],'Email/import',{'accountId':a['id'],'emails':{'two':{'blobId':upload['blobId'],'mailboxIds':{inbox:True}}}})[1]['created']['two']
        args={'accountId':a['id'],'ids':[first['id'],second['id']]};self.assertEqual(self.jmap(tokens[0],'Email/get',args)[1]['type'],'tooLarge')
        summary=self.jmap(tokens[0],'Email/get',dict(args,properties=['id','subject','size']))[1];self.assertEqual(len(summary['list']),2);self.assertTrue(all('bodyValues' not in v for v in summary['list']))
        duplicate=self.jmap(tokens[0],'Email/get',{'accountId':a['id'],'ids':[first['id']]*100})[1];self.assertEqual(len(duplicate['list']),1)
    def test_72_mime_quoted_printable_strict_errors_empty_and_soft_breaks(self):
        for kind,body in [('application/octet-stream',b'=GG'),('text/plain',b'=GG'),('application/octet-stream',b'=')]:
            raw=b'Content-Type: '+kind.encode()+b'\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\n'+body
            _,_,a,tokens,_,message=self.mime_fixture(raw)
            self.assertEqual(self.part_get(tokens[0],a['id'],'p_'+message['id']+'_1')[0],400)
            self.assertEqual(self.jmap(tokens[0],'Email/get',{'accountId':a['id'],'ids':[message['id']],'properties':['bodyValues'],'fetchTextBodyValues':True})[1]['type'],'invalidData')
            self.assertEqual(self.raw_download(tokens[0],a['id'],message['blobId']),(200,raw))
        for body,expected in [(b'',b''),(b'first=\r\nsecond=3D\r\nthird',b'firstsecond=\r\nthird')]:
            raw=b'Content-Type: text/plain\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\n'+body
            _,_,a,tokens,_,message=self.mime_fixture(raw)
            self.assertEqual(self.part_get(tokens[0],a['id'],'p_'+message['id']+'_1')[:2],(200,expected))
            value=self.jmap(tokens[0],'Email/get',{'accountId':a['id'],'ids':[message['id']],'properties':['bodyValues'],'fetchTextBodyValues':True})[1]['list'][0]['bodyValues']['1']
            self.assertEqual(value['value'],expected.decode().replace('\r\n','\n'));self.assertFalse(value['isEncodingProblem'])
