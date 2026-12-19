"""Read-only message interpretation with private, origin-bound nested parts."""
import base64,uuid
from hosted_mime import FIELDS

INNER = ('Subject: Synthetic parsed café\r\nFrom: Hélo <hello@example.invalid>\r\n'
         'MIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=inner\r\n\r\n'
         '--inner\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nInner café\r\nsecond\r\n'
         '--inner\r\nContent-Type: application/octet-stream\r\nContent-Disposition: attachment; filename="tiny.bin"\r\n'
         'Content-Transfer-Encoding: base64\r\n\r\nAAEC/w==\r\n--inner--\r\n').encode()
def attached(raw,kind=b'message/rfc822'):
    return b'Subject: Synthetic parse envelope\r\nContent-Type: '+kind+b'\r\nContent-Transfer-Encoding: base64\r\n\r\n'+base64.b64encode(raw)

class ParseCases:
    def parse_upload(self,token,account,raw):
        status,item=self.call('POST','/jmap/upload/'+account,raw=raw,token=token,extra_headers={'Content-Type':'message/rfc822'})
        self.assertEqual(status,201);return item['blobId']
    def parse_call(self,token,account,blobs,**extra):
        return self.jmap(token,'Email/parse',dict(accountId=account,blobIds=blobs,**extra))
    def test_79_parse_projection_partition_defaults_and_read_only_state(self):
        _,_,a,tokens,_,message=self.mime_fixture(INNER)
        state=self.jmap(tokens[0],'Email/get',{'accountId':a['id'],'ids':[]})[1]['state']
        r=self.parse_call(tokens[0],a['id'],[message['blobId'],message['blobId'],'missing'])
        self.assertEqual(r[0],'Email/parse');v=r[1];self.assertEqual(v['notFound'],['missing']);self.assertIsNone(v['notParsable']);self.assertEqual(len(v['parsed']),1)
        parsed=v['parsed'][message['blobId']];self.assertEqual(len(parsed),17);self.assertNotIn('id',parsed);self.assertNotIn('bodyStructure',parsed);self.assertEqual(parsed['bodyValues'],{});self.assertEqual(parsed['subject'],'Synthetic parsed café');self.assertIn('Inner café',parsed['preview'])
        props=['id','threadId','mailboxIds','keywords','receivedAt','blobId','size','headers','bodyStructure','bodyValues']
        value=self.parse_call(tokens[0],a['id'],[message['blobId']],properties=props,bodyProperties=FIELDS,fetchAllBodyValues=True,maxBodyValueBytes=9007199254740991)[1]['parsed'][message['blobId']]
        for key in ['id','threadId','mailboxIds','keywords','receivedAt']:self.assertIsNone(value[key])
        self.assertEqual(value['size'],len(INNER));self.assertEqual(value['blobId'],message['blobId']);self.assertTrue(value['headers']);self.assertEqual(value['bodyValues']['1.1']['value'],'Inner café\nsecond')
        self.assertEqual(value['bodyStructure']['subParts'][1]['blobId'],'p_'+message['id']+'_1_2')
        empty=self.parse_call(tokens[0],a['id'],[],properties=[])[1];self.assertEqual(empty,dict(accountId=a['id'],parsed=None,notParsable=None,notFound=None))
        self.assertEqual(self.parse_call(tokens[0],a['id'],[message['blobId']],properties=[])[1]['parsed'][message['blobId']],{})
        self.assertEqual(self.jmap(tokens[0],'Email/get',{'accountId':a['id'],'ids':[]})[1]['state'],state)
        cap=self.call('GET','/jmap/session',token=tokens[0])[1]['capabilities']['urn:kurriermail:params:jmap:mail-preview'];self.assertTrue(cap['features']['emailParse']);self.assertEqual(cap['maxParseWorkBytes'],67108864);self.assertTrue(all(type(x) is bool for x in cap['features'].values()))
        for extra in [dict(properties=None),dict(bodyProperties=None),dict(fetchTextBodyValues=None),dict(maxBodyValueBytes=None),dict(maxBodyValueBytes=-1),dict(maxBodyValueBytes=1.5),dict(maxBodyValueBytes=9007199254740992),dict(properties=['header:From:asDate']),dict(bodyProperties=['unknown']),dict(unknown=True)]:
            self.assertEqual(self.parse_call(tokens[0],a['id'],[message['blobId']],**extra)[1]['type'],'invalidArguments')
        self.assertEqual(self.parse_call(tokens[0],a['id'],['missing']*101)[1]['type'],'invalidArguments')
    def test_80_parse_attached_rfc822_global_nested_bytes_and_restart(self):
        outer=attached(attached(INNER,b'message/global'))
        _,_,a,tokens,_,message=self.mime_fixture(outer)
        first='p_'+message['id']+'_1'
        one=self.parse_call(tokens[1],a['id'],[first],properties=['bodyStructure'],bodyProperties=FIELDS)[1]['parsed'][first]
        middle=one['bodyStructure']['blobId'];self.assertEqual(middle,'d1_e_'+message['id']+'_1_m_1')
        self.assertEqual(self.part_get(tokens[1],a['id'],middle)[:2],(200,INNER))
        two=self.parse_call(tokens[1],a['id'],[middle],properties=['bodyStructure','bodyValues'],bodyProperties=FIELDS,fetchAllBodyValues=True)[1]['parsed'][middle]
        binary=two['bodyStructure']['subParts'][1]['blobId'];text=two['bodyStructure']['subParts'][0]['blobId']
        self.assertEqual(binary,'d1_e_'+message['id']+'_1_m_1_m_1_2');self.assertEqual(self.part_get(tokens[1],a['id'],binary)[:2],(200,b'\x00\x01\x02\xff'))
        self.assertEqual(self.part_get(tokens[1],a['id'],text)[:2],(200,'Inner café\r\nsecond'.encode()))
        self.restart_hosted('parse-parts');self.assertEqual(self.part_get(tokens[1],a['id'],binary)[:2],(200,b'\x00\x01\x02\xff'))
        self.assertEqual(self.raw_download(tokens[1],a['id'],message['blobId']),(200,outer))
    def test_81_parse_upload_descendants_keep_owner_and_origin_isolation(self):
        tenant,people,a,tokens,_,message=self.mime_fixture(INNER)
        private=self.parse_upload(tokens[0],a['id'],INNER)
        response=self.parse_call(tokens[0],a['id'],[private],properties=['bodyStructure'],bodyProperties=FIELDS)[1]['parsed'][private]
        part=response['bodyStructure']['subParts'][1]['blobId'];self.assertTrue(part.startswith('d1_u_'))
        self.assertEqual(self.part_get(tokens[0],a['id'],part)[:2],(200,b'\x00\x01\x02\xff'))
        # Identical shared canonical bytes cannot disclose the private upload handle.
        self.assertEqual(self.parse_call(tokens[1],a['id'],[private,part])[1]['notFound'],[private,part]);self.assertEqual(self.part_get(tokens[1],a['id'],part)[0],404)
        self.assertIn(message['blobId'],self.parse_call(tokens[1],a['id'],[message['blobId']])[1]['parsed'])
        self.put('/v1/tenants/'+tenant['id']+'/accounts/'+a['id']+'/grants/'+people[0]['id'],{'read':True,'modify':False,'sendAsAddressIds':[]})
        self.assertIn(private,self.parse_call(tokens[0],a['id'],[private],properties=[])[1]['parsed'])
        _,_,other,other_tokens,_,_=self.mime_fixture(INNER)
        self.assertEqual(self.parse_call(other_tokens[0],other['id'],[private,part,message['blobId']])[1]['notFound'],[private,part,message['blobId']])
    def test_82_parse_malformed_unknown_empty_and_result_partition(self):
        _,_,a,tokens,_,_=self.mime_fixture(INNER)
        malformed=self.parse_upload(tokens[0],a['id'],b'Content-Type: text/plain\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\n=GG')
        empty=self.parse_upload(tokens[0],a['id'],b'Content-Type: application/octet-stream\r\n\r\n')
        unknown=self.parse_upload(tokens[0],a['id'],b'Content-Type: text/plain; charset=unknown-charset\r\nContent-Transfer-Encoding: strange\r\n\r\nraw\xff\r\nline')
        response=self.parse_call(tokens[0],a['id'],[malformed,empty,'missing',unknown,malformed],properties=['bodyValues','bodyStructure'],bodyProperties=FIELDS,fetchAllBodyValues=True)[1]
        self.assertEqual(response['notParsable'],[malformed]);self.assertEqual(response['notFound'],['missing']);self.assertEqual(set(response['parsed']),{empty,unknown})
        v=response['parsed'][unknown];self.assertTrue(v['bodyValues']['1']['isEncodingProblem']);self.assertEqual(self.part_get(tokens[0],a['id'],v['bodyStructure']['blobId'])[:2],(200,b'raw\xff\r\nline'))
        self.assertEqual(self.part_get(tokens[0],a['id'],response['parsed'][empty]['bodyStructure']['blobId'])[:2],(200,b''))
        self.assertEqual(self.parse_call(tokens[0],a['id'],[malformed],properties=[])[1]['notParsable'],[malformed])
    def test_83_parse_cumulative_source_interpretation_and_work_budgets(self):
        _,_,a,tokens,inbox,first=self.mime_fixture(b'Subject: Parse budget\r\n\r\n'+b'x'*(9*1024*1024))
        duplicate=self.parse_upload(tokens[0],a['id'],b'Subject: Parse budget\r\n\r\n'+b'x'*(9*1024*1024))
        self.assertIn(first['blobId'],self.parse_call(tokens[0],a['id'],[first['blobId']],properties=['subject'])[1]['parsed'])
        self.assertEqual(self.parse_call(tokens[0],a['id'],[first['blobId'],duplicate],properties=['subject'])[1]['type'],'tooLarge')
        different=self.parse_upload(tokens[0],a['id'],b'Subject: Parse other\r\n\r\n'+b'y'*(9*1024*1024))
        self.assertEqual(self.parse_call(tokens[0],a['id'],[first['blobId'],different],properties=['subject'])[1]['type'],'tooLarge')
        # Nested stages share the same work budget, not one64MiB budget per boundary.
        nested=attached(attached(b'Subject: Parse deep work\r\n\r\n'+b'z'*(8*1024*1024)))
        uploaded=self.parse_upload(tokens[0],a['id'],nested)
        derived='d1_u_'+uploaded[2:]+'_1_m_1'
        self.assertEqual(self.parse_call(tokens[0],a['id'],[derived],properties=['subject'])[1]['type'],'tooLarge')
    def test_84_parse_canonical_nested_grammar_and_output_depth(self):
        _,_,a,tokens,_,message=self.mime_fixture(b'\r\npayload')
        private=self.parse_upload(tokens[0],a['id'],b'Subject: Grammar wrapper\r\n\r\n'*9+b'payload');prefix='d1_u_'+private[2:]+'_'
        maximum=prefix+'_m_'.join(['1']*9)
        self.assertEqual(self.part_get(tokens[0],a['id'],maximum)[:2],(200,b'payload'))
        self.assertEqual(self.parse_call(tokens[0],a['id'],[maximum],properties=[])[1]['notParsable'],[maximum])
        invalid=[prefix+x for x in ['', '1_m_', '1_m__m_1', '2','1_01','1_0','1_513','1_m_2','1_m_01','_m_'.join(['1']*10)]]
        invalid+=['d1_e_'+message['id']+'_1','d1_u_'+uuid.UUID(private[2:]).hex+'_1','d1_u_'+private[2:].upper()+'_1']
        self.assertEqual(self.parse_call(tokens[0],a['id'],invalid)[1]['notFound'],invalid)
        for blob in invalid:self.assertEqual(self.part_get(tokens[0],a['id'],blob)[0],404)

    def test_85_large_encoded_message_import_canonical_part_and_explicit_parse(self):
        inner=b'Subject: Large valid attached message\r\nContent-Type: text/plain\r\n\r\n'+b'x'*100000
        raw=attached(inner)
        _,_,a,tokens,_,message=self.mime_fixture(raw)
        value=self.parse_call(tokens[1],a['id'],[message['blobId']],properties=['bodyStructure'],bodyProperties=FIELDS)[1]['parsed'][message['blobId']]
        part=value['bodyStructure']['blobId'];self.assertEqual(part,'p_'+message['id']+'_1')
        self.assertEqual(self.part_get(tokens[1],a['id'],part)[:2],(200,inner))
        self.assertEqual(self.jmap(tokens[1],'Email/get',{'accountId':a['id'],'ids':[message['id']],'properties':['bodyStructure'],'bodyProperties':FIELDS})[1]['list'][0]['bodyStructure']['blobId'],part)
        nested=self.parse_call(tokens[1],a['id'],[part],properties=['subject','bodyStructure'],bodyProperties=FIELDS)[1]['parsed'][part]
        self.assertEqual(nested['subject'],'Large valid attached message');self.assertEqual(self.part_get(tokens[1],a['id'],nested['bodyStructure']['blobId'])[:2],(200,b'x'*100000))
        self.assertEqual(self.raw_download(tokens[1],a['id'],message['blobId']),(200,raw))
