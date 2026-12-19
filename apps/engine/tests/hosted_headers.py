"""Canonical opt-in headers: no cache repair, new mail state or remote fetch."""
import uuid

RAW=(b'Subject: Legacy header first\r\nSubject: =?utf-8?Q?New_cafe=CC=81?=\r\n'
     b'From: =?utf-8?Q?H=C3=A9lo?= <one@example.invalid>\r\nFrom: Second <two@example.invalid>\r\n'
     b'To: a@example.invalid, Friends: b@example.invalid, c@example.invalid;, d@example.invalid\r\n'
     b'Bcc: Undisclosed:;\r\n'
     b'X-Test: first\r\nX-TEST:  second\r\n\tcontinued\x00\xff\r\n'
     b'References: (comment) <one@example.invalid> <two@[127.0.0.1]>\r\nReferences: invalid\r\n'
     b'Date: Fri, 21 Nov 1997 09:55:06 -0600\r\nDate: invalid\r\nX-Leap-Date: Sat, 31 Dec 2016 23:59:60 +0000\r\n'
     b'List-Unsubscribe: (help) <mailto:list@example.invalid>, <https://example.invalid/a(b)>\r\n'
     b'List-Unsubscribe: invalid\r\nContent-Type: text/plain\r\n\r\nHeader fixture body.')

class HeaderCases:
    def header_get(self,token,account,ids,properties,**extra):
        return self.jmap(token,'Email/get',dict(accountId=account,ids=ids,properties=properties,**extra))
    def test_86_header_raw_last_all_case_and_legacy_cache_are_separate(self):
        _,_,a,tokens,_,message=self.mime_fixture(RAW)
        before=self.header_get(tokens[0],a['id'],[message['id']],['subject'])[1]
        properties=['headers','header:Subject','header:sUbJeCt:asText','header:X-Test:all','header:Missing','header:Missing:asRaw:all','subject']
        response=self.header_get(tokens[0],a['id'],[message['id'],message['id']],properties)[1];self.assertEqual(len(response['list']),1);value=response['list'][0]
        self.assertEqual(value['header:Subject'],' =?utf-8?Q?New_cafe=CC=81?=');self.assertEqual(value['header:sUbJeCt:asText'],'New café')
        self.assertEqual(value['header:X-Test:all'],[' first','  second\r\n\tcontinued\ufffd']);self.assertIsNone(value['header:Missing']);self.assertEqual(value['header:Missing:asRaw:all'],[])
        self.assertEqual(value['subject'],'Legacy header first');self.assertEqual(value['headers'][0],{'name':'Subject','value':' Legacy header first'})
        self.assertEqual(response['state'],before['state']);self.assertEqual(self.raw_download(tokens[0],a['id'],message['blobId']),(200,RAW))
        self.restart_hosted('header-projection');self.assertEqual(self.header_get(tokens[0],a['id'],[message['id']],['subject'])[1]['list'],before['list'])
        session=self.call('GET','/jmap/session',token=tokens[0])[1]['capabilities']['urn:kurriermail:params:jmap:mail-preview'];self.assertTrue(session['features']['headerProjections']);self.assertEqual(session['maxHeaderWorkBytes'],67108864)
    def test_87_header_forms_keep_groups_occurrences_dates_ids_and_urls(self):
        _,_,a,tokens,_,message=self.mime_fixture(RAW)
        properties=['header:From:asAddresses:all','header:To:asGroupedAddresses','header:To:asAddresses','header:Bcc:asGroupedAddresses','header:References:asMessageIds:all','header:Date:asDate:all','header:List-Unsubscribe:asURLs:all','header:X-Leap-Date:asDate']
        value=self.header_get(tokens[1],a['id'],[message['id']],properties)[1]['list'][0]
        self.assertEqual(value['header:From:asAddresses:all'],[[{'name':'Hélo','email':'one@example.invalid'}],[{'name':'Second','email':'two@example.invalid'}]])
        self.assertEqual(len(value['header:To:asGroupedAddresses']),3);self.assertEqual(value['header:To:asGroupedAddresses'][1]['name'],'Friends');self.assertEqual(len(value['header:To:asAddresses']),4)
        self.assertEqual(value['header:To:asAddresses'][3]['email'],'d@example.invalid')
        self.assertEqual(value['header:Bcc:asGroupedAddresses'],[{'name':'Undisclosed','addresses':[]}])
        self.assertEqual(value['header:References:asMessageIds:all'],[['one@example.invalid','two@[127.0.0.1]'],None]);self.assertEqual(value['header:Date:asDate:all'],['1997-11-21T09:55:06-06:00',None])
        self.assertEqual(value['header:List-Unsubscribe:asURLs:all'],[['mailto:list@example.invalid','https://example.invalid/a(b)'],None])
        self.assertEqual(value['header:X-Leap-Date:asDate'],'2016-12-31T23:59:60Z')
    def test_88_header_parse_matches_root_get_without_fake_email_identity(self):
        _,_,a,tokens,_,message=self.mime_fixture(RAW);blob=self.parse_upload(tokens[0],a['id'],RAW)
        properties=['header:Subject:asText','header:From:asAddresses:all','header:X-Test:all','header:Date:asDate:all','headers']
        get=self.header_get(tokens[0],a['id'],[message['id']],properties)[1]['list'][0]
        parsed=self.parse_call(tokens[0],a['id'],[blob],properties=properties+['blobId','id'])[1]['parsed'][blob]
        self.assertIsNone(parsed['id']);self.assertEqual(parsed['blobId'],blob)
        for key in properties:self.assertEqual(parsed[key],get[key])
        self.assertEqual(self.parse_call(tokens[1],a['id'],[blob],properties=properties)[1]['notFound'],[blob])
    def test_89_header_only_get_recovers_malformed_body_without_decoding(self):
        raw=b'Subject: Body remains strict\r\nContent-Type: text/plain\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\n=GG'
        _,_,a,tokens,_,message=self.mime_fixture(raw)
        value=self.header_get(tokens[0],a['id'],[message['id']],['header:Subject:asText','headers'],bodyProperties=['header:Content-Type'])[1]['list'][0]
        self.assertEqual(value['header:Subject:asText'],'Body remains strict');self.assertNotIn('bodyStructure',value)
        self.assertEqual(self.header_get(tokens[0],a['id'],[message['id']],['header:Subject:asText','bodyStructure'])[1]['type'],'invalidData')
        self.assertEqual(self.parse_call(tokens[0],a['id'],[message['blobId']],properties=['header:Subject:asText'])[1]['notParsable'],[message['blobId']])
        self.assertEqual(self.raw_download(tokens[0],a['id'],message['blobId']),(200,raw))
    def test_90_header_body_properties_use_each_opaque_message_node(self):
        inner=b'Subject: Inner header message\r\nX-Scope: inner\r\n\r\nInner body'
        raw=(b'X-Scope: root\r\nContent-Type: multipart/mixed; boundary=x\r\n\r\n--x\r\nX-Scope: body\r\nContent-Type: text/plain\r\n\r\nBody\r\n--x\r\nX-Scope: attachment\r\nContent-Type: message/rfc822\r\n\r\n'+inner+b'\r\n--x--\r\n')
        _,_,a,tokens,_,message=self.mime_fixture(raw)
        fields=['partId','blobId','subParts','header:X-Scope:asText','header:Content-Type','headers']
        value=self.header_get(tokens[0],a['id'],[message['id']],['header:X-Scope:asText','bodyStructure','textBody','attachments'],bodyProperties=fields)[1]['list'][0]
        root=value['bodyStructure'];self.assertEqual(value['header:X-Scope:asText'],'root');self.assertEqual(root['header:X-Scope:asText'],'root')
        self.assertEqual(root['subParts'][0]['header:X-Scope:asText'],'body');attachment=value['attachments'][0];self.assertEqual(attachment['header:X-Scope:asText'],'attachment');self.assertEqual(attachment['blobId'],'p_'+message['id']+'_1_2')
        self.assertEqual(self.part_get(tokens[0],a['id'],attachment['blobId'])[:2],(200,inner))
        parsed=self.parse_call(tokens[0],a['id'],[attachment['blobId']],properties=['header:X-Scope:asText','bodyStructure'],bodyProperties=fields)[1]['parsed'][attachment['blobId']]
        self.assertEqual(parsed['header:X-Scope:asText'],'inner');self.assertTrue(parsed['bodyStructure']['blobId'].startswith('d1_e_'))
    def test_91_header_validation_input_counts_and_work_are_bounded(self):
        _,_,a,tokens,inbox,message=self.mime_fixture(b'Subject: Header budget\r\nX-Abcdefghijklmnopqrst: '+b'x'*60000+b'\r\n\r\nBody')
        raw=self.raw_download(tokens[0],a['id'],message['blobId'])[1];upload=self.parse_upload(tokens[0],a['id'],raw)
        imported=self.jmap(tokens[0],'Email/import',{'accountId':a['id'],'emails':{str(i):{'blobId':upload,'mailboxIds':{inbox:True}} for i in range(7)}})[1]['created']
        ids=[message['id']]+[v['id'] for v in imported.values()]
        name='X-Abcdefghijklmnopqrst'
        # Skip punctuation bits so every requested key is distinct.
        selectors=['header:'+('X-' if i&1 else 'x-')+''.join(c.upper() if (i>>(n+1))&1 else c.lower() for n,c in enumerate(name[2:]))+':asRaw' for i in range(100)]
        self.assertEqual(len(set(selectors)),100)
        duplicate=self.header_get(tokens[0],a['id'],[ids[0]]*100,[selectors[0]]*100)[1]['list'];self.assertEqual(len(duplicate),1);self.assertEqual(len(duplicate[0]),2)
        self.assertEqual(self.header_get(tokens[0],a['id'],ids,selectors)[1]['type'],'tooLarge')
        for bad in ['header:Date:asText','header:From:asDate','header::all','header:X:all:asText','header:X:astext','header:X:asRaw:all:all','header:'+('a'*256)]:
            self.assertEqual(self.header_get(tokens[0],a['id'],[str(uuid.uuid4())],[bad])[1]['type'],'invalidArguments')
            self.assertEqual(self.parse_call(tokens[0],a['id'],['missing'],properties=[bad])[1]['type'],'invalidArguments')
        self.assertEqual(self.header_get(tokens[0],a['id'],[ids[0]]*101,[selectors[0]])[1]['type'],'invalidArguments')
        self.assertEqual(self.header_get(tokens[0],a['id'],[ids[0]],[selectors[0]]*101)[1]['type'],'invalidArguments')
        self.assertEqual(self.header_get(tokens[0],a['id'],[ids[0]],['headers'],bodyProperties=['partId']*101)[1]['type'],'invalidArguments')
    def test_92_header_text_folding_nfc_literal_words_and_result_order(self):
        raw=('Subject: Text edges\r\nX-Fold: first\r\n\tcontinued\r\nX-NFC: e\u0301\r\nX-Literal: prefix=?utf-8?Q?literal?=suffix\r\nX-Quoted: "=?utf-8?Q?literal?=" <a@example.invalid>\r\nX-Alt-ID: (comment) <müller@example.invalid>\r\n\r\nBody').encode()
        _,_,a,tokens,inbox,one=self.mime_fixture(raw);up=self.parse_upload(tokens[0],a['id'],raw)
        two=self.jmap(tokens[0],'Email/import',{'accountId':a['id'],'emails':{'two':{'blobId':up,'mailboxIds':{inbox:True}}}})[1]['created']['two']
        properties=['header:X-Fold:asText','header:X-NFC:asText','header:X-Literal:asText','header:X-Quoted:asAddresses','header:X-Alt-ID:asMessageIds']
        response=self.header_get(tokens[0],a['id'],[two['id'],one['id'],two['id'],'missing'],properties)[1]
        self.assertEqual([v['id'] for v in response['list']],[two['id'],one['id']]);self.assertEqual(response['notFound'],['missing'])
        value=response['list'][0];self.assertEqual(value['header:X-Fold:asText'],'first\tcontinued');self.assertEqual(value['header:X-NFC:asText'],'é');self.assertEqual(value['header:X-Literal:asText'],'prefix=?utf-8?Q?literal?=suffix')
        self.assertEqual(value['header:X-Quoted:asAddresses'][0]['name'],'=?utf-8?Q?literal?=');self.assertEqual(value['header:X-Alt-ID:asMessageIds'],['müller@example.invalid'])
    def test_93_obsolete_message_id_cfws_and_resent_field_forms(self):
        raw=b'Subject: Obsolete header compatibility\r\nReferences: <(comment)one@example.invalid>\r\nReferences: <one (c) two@example.invalid>\r\nIn-Reply-To: <two (comment) @ example.invalid>\r\nResent-Reply-To: Friends: a@example.invalid;\r\n\r\nBody'
        _,_,a,tokens,_,message=self.mime_fixture(raw);upload=self.parse_upload(tokens[0],a['id'],raw)
        properties=['header:References:asMessageIds:all','header:In-Reply-To:asMessageIds','header:Resent-Reply-To:asGroupedAddresses']
        get=self.header_get(tokens[0],a['id'],[message['id']],properties)[1]['list'][0]
        parsed=self.parse_call(tokens[0],a['id'],[upload],properties=properties)[1]['parsed'][upload]
        for value in [get,parsed]:
            self.assertEqual(value['header:References:asMessageIds:all'],[['one@example.invalid'],None])
            self.assertEqual(value['header:In-Reply-To:asMessageIds'],['two@example.invalid'])
            self.assertEqual(value['header:Resent-Reply-To:asGroupedAddresses'],[{'name':'Friends','addresses':[{'name':None,'email':'a@example.invalid'}]}])
        for form in ['Text','Date','MessageIds','URLs']:
            field='header:Resent-Reply-To:as'+form
            self.assertEqual(self.header_get(tokens[0],a['id'],['missing'],[field])[1]['type'],'invalidArguments')
            self.assertEqual(self.parse_call(tokens[0],a['id'],['missing'],properties=[field])[1]['type'],'invalidArguments')
            self.assertEqual(self.header_get(tokens[0],a['id'],[message['id']],['bodyStructure'],bodyProperties=[field])[1]['type'],'invalidArguments')
        self.assertEqual(self.raw_download(tokens[0],a['id'],message['blobId']),(200,raw))
    def test_94_language_tagged_encoded_words_preserve_known_charset(self):
        raw=b'Subject: =?utf-8*fr?Q?caf=C3=A9?=\r\nFrom: =?utf-8*fr?Q?caf=C3=A9?= <one@example.invalid>\r\n\r\nBody'
        _,_,a,tokens,_,message=self.mime_fixture(raw);upload=self.parse_upload(tokens[0],a['id'],raw)
        properties=['header:Subject:asText','header:From:asAddresses']
        get=self.header_get(tokens[0],a['id'],[message['id']],properties)[1]['list'][0]
        parsed=self.parse_call(tokens[0],a['id'],[upload],properties=properties)[1]['parsed'][upload]
        for value in [get,parsed]:
            self.assertEqual(value['header:Subject:asText'],'café')
            self.assertEqual(value['header:From:asAddresses'],[{'name':'café','email':'one@example.invalid'}])
        self.assertEqual(self.raw_download(tokens[0],a['id'],message['blobId']),(200,raw))
    def test_95_q_encoded_words_starting_with_escape_keep_full_payload(self):
        raw=b'Subject: =?UTF-8?Q?=C3=81l=C3=AFce?=\r\nFrom: =?UTF-8*fr?Q?=C3=81l=C3=AFce?= <alice@example.invalid>\r\nTo: =?UTF-8*fr?Q?=C3=81l=C3=AFce?=: alice@example.invalid;\r\n\r\nBody'
        _,_,a,tokens,_,message=self.mime_fixture(raw);upload=self.parse_upload(tokens[0],a['id'],raw)
        properties=['header:Subject:asText','header:From:asAddresses','header:To:asGroupedAddresses']
        get=self.header_get(tokens[0],a['id'],[message['id']],properties)[1]['list'][0]
        parsed=self.parse_call(tokens[0],a['id'],[upload],properties=properties)[1]['parsed'][upload]
        for value in [get,parsed]:
            self.assertEqual(value['header:Subject:asText'],'Álïce')
            self.assertEqual(value['header:From:asAddresses'],[{'name':'Álïce','email':'alice@example.invalid'}])
            self.assertEqual(value['header:To:asGroupedAddresses'],[{'name':'Álïce','addresses':[{'name':None,'email':'alice@example.invalid'}]}])
        self.assertEqual(self.raw_download(tokens[0],a['id'],message['blobId']),(200,raw))
    def test_96_group_boundary_preserves_following_mailboxes_and_literals(self):
        raw=b'Subject: Group boundary\r\nTo: Team: "Bob, B" <bob@example.invalid>, carol@example.invalid;, lone@example.invalid\r\nCc: =?UTF-8?Q?=C3=89quipe?=: b@example.invalid; (nested(c)) , Empty:;, Tail <"comma,name"@example.invalid>, <left@[a;,b]>\r\n\r\nBody'
        _,_,a,tokens,_,message=self.mime_fixture(raw);upload=self.parse_upload(tokens[0],a['id'],raw)
        properties=['header:To:asAddresses','header:To:asGroupedAddresses','header:Cc:asAddresses','header:Cc:asGroupedAddresses']
        get=self.header_get(tokens[0],a['id'],[message['id']],properties)[1]['list'][0]
        parsed=self.parse_call(tokens[0],a['id'],[upload],properties=properties)[1]['parsed'][upload]
        for value in [get,parsed]:
            self.assertEqual([a['email'] for a in value['header:To:asAddresses']],['bob@example.invalid','carol@example.invalid','lone@example.invalid'])
            self.assertEqual(value['header:To:asGroupedAddresses'][1]['addresses'][0]['email'],'lone@example.invalid')
            self.assertEqual([a['email'] for a in value['header:Cc:asAddresses']],['b@example.invalid','"comma,name"@example.invalid','left@[a;,b]'])
            self.assertEqual([g['name'] for g in value['header:Cc:asGroupedAddresses']],['Équipe','Empty',None])
        self.assertEqual(self.raw_download(tokens[0],a['id'],message['blobId']),(200,raw))
