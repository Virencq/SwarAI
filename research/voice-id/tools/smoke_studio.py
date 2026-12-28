import re
from http.server import ThreadingHTTPServer, SimpleHTTPRequestHandler
from threading import Thread
from pathlib import Path
from playwright.sync_api import sync_playwright,expect
import io
import os
import wave

# Local-only browser smoke with controlled API responses; no engine is started.
class Handler(SimpleHTTPRequestHandler):
 def do_GET(self):
  if self.path=='/':self.path='/web/index.html'
  super().do_GET()
server=ThreadingHTTPServer(('127.0.0.1',0),Handler)
Thread(target=server.serve_forever,daemon=True).start()
base=f'http://127.0.0.1:{server.server_port}'
os.chdir(Path(__file__).resolve().parents[1])
buf=io.BytesIO()
with wave.open(buf,"wb") as writer:
 writer.setparams((1,2,8000,0,"NONE","not compressed"))
 writer.writeframes(bytes(16000))
wav=buf.getvalue()
# The numeric RIFF size must not be decoded as a text field. Here the first
# two size bytes form a UTF-8 sequence; the odd metadata chunk has one pad.
frames=bytes(0xA9C2-46)
alternate_wav=(b'RIFF'+(0xA9C2).to_bytes(4,'little')+wav[8:36]+b'JUNK'+bytes([1,0,0,0])+b'x\0'
               +b'data'+len(frames).to_bytes(4,'little')+frames)
assert len(alternate_wav)==0xA9C2+8
with sync_playwright() as pw:
 browser=pw.chromium.launch(executable_path=os.getenv('SWARAI_CHROMIUM') or None)
 for width in (1440,390,320):
  page=browser.new_page(viewport={'width':width,'height':900},accept_downloads=True)
  errors=[]; page.on('pageerror',lambda err:errors.append(str(err)))
  sends=[]; state={'ready':False,'flash':False,'response':'valid'}; received=[]
  def health(r):
   if state.get('offline'):
    r.fulfill(status=503, json={'status':'not-ready'}); return
   payload={'status':'ok','service':'swarai-api','version':'0.1.0','tts_configured':True,'tts_product_ready':state['ready'],'tts_flash_preview_configured':state['flash'],'stt_configured':False}
   if state.get('invalid_health') == 'partial':
    del payload['tts_flash_preview_configured']
   elif state.get('invalid_health') == 'wrong_service':
    payload['service'] = 'another-local-api'
   elif state.get('invalid_health') == 'wrong_type':
    payload['tts_flash_preview_configured'] = 'true'
   elif state.get('invalid_health') == 'inconsistent':
    payload.update(tts_configured=False, tts_product_ready=True)
   r.fulfill(json=payload)
  def speech(r):
   sends.append(r.request.post_data_json)
   if state['response']=='bad':r.fulfill(status=429,json={'message':'Engine busy. Retry shortly.'})
   elif state['response']=='invalid':r.fulfill(body=b'X'*60,content_type='audio/wav')
   elif state['response']=='truncated':r.fulfill(body=wav[:-10],content_type='audio/wav')
   elif state['response']=='short_chunk':r.fulfill(body=wav[:40]+(len(wav)-40).to_bytes(4,'little')+wav[44:],content_type='audio/wav')
   elif state['response']=='no_audio':r.fulfill(body=wav[:36]+b'JUNK'+wav[40:],content_type='audio/wav')
   elif state['response']=='wrong_format':r.fulfill(body=wav[:20]+bytes([3,0])+wav[22:],content_type='audio/wav')
   elif state['response']=='valid_extra_chunk':r.fulfill(body=alternate_wav,content_type='audio/wav')
   else:r.fulfill(body=wav,content_type='audio/wav')
  preview_sends=[]
  def preview(r):
   preview_sends.append(r.request.post_data_json)
   if state['response']=='disconnected':
    r.abort('connectionreset'); return
   if state['response']=='change_while_pending':
    page.evaluate("() => {\n      const field = document.getElementById('ttsText');\n      field.value = 'Please quotation भेज दीजिए।';\n      field.dispatchEvent(new Event('input', {bubbles:true}));\n    }")
   r.fulfill(body=wav,content_type='audio/wav')
  def stt(r):
   received.append(r.request.headers)
   r.fulfill(json={'text':'नमस्ते','language':'hi','segments':[]})
  page.route('**/health',health);page.route('**/v1/audio/speech',speech);page.route('**/v1/audio/transcriptions',stt)
  page.route('**/v1/audio/speech/flash-preview',preview)
  page.goto(base)
  expect(page.get_by_text('These slots are a preview.',exact=False)).to_be_visible()
  expect(page.get_by_role('radio')).to_have_count(4)
  page.get_by_role('button',name='Try Hinglish').click()
  expect(page.locator('#ttsText')).to_have_value('Please dispatch se pehle battery backup check kar lijiye.')
  expect(page.get_by_role('button',name='Generate speech')).to_be_disabled()
  assert page.evaluate('document.documentElement.scrollWidth === innerWidth'), width
  state['ready']=True;page.reload()
  expect(page.get_by_text('Four-voice engine configured.')).to_be_visible()
  page.get_by_role('button',name='Try Hinglish').click()
  page.get_by_role('radio',name='Male Professional Clear · Confident',exact=True).check()
  page.get_by_role('button',name='Generate speech').click()
  expect(page.get_by_text('Audio ready.')).to_be_visible()
  if width <= 740:
   # On a narrow phone, the take must appear below the controls that generated it.
   generate=page.get_by_role('button',name='Generate speech')
   take=page.get_by_role('link',name='Download WAV')
   assert take.bounding_box()['y'] >= generate.bounding_box()['y'] + generate.bounding_box()['height']
   generate.focus()
   page.keyboard.press('Tab')
   expect(take).to_be_focused()
  assert sends[-1]=={'text':'Please dispatch se pehle battery backup check kar lijiye.','language':'hinglish_in','voice':'m2_male_professional'}
  meta=page.locator('#audioMeta').inner_text()
  assert re.search(r'WAV ready in \d+\.\d{2} s$',meta),meta
  page.select_option('#previewPace','1.08')
  expect(page.locator('#audioMeta')).to_have_text(meta)
  assert abs(page.locator('#player').evaluate('(audio) => audio.playbackRate')-1.08)<.0001
  with page.expect_download() as d:page.get_by_role('link',name='Download WAV').click()
  assert d.value.suggested_filename=='swarai-m2-male-professional-hinglish.wav'
  assert d.value.path().read_bytes()==wav
  state['response']='bad';page.get_by_role('button',name='Generate speech').click()
  expect(page.get_by_text('Engine busy. Retry shortly.',exact=False)).to_be_visible()
  expect(page.locator('#previousTake')).to_be_visible()
  expect(page.get_by_role('link',name='Download WAV')).to_be_visible()
  expect(page.locator('#audioMeta')).to_have_text(meta)
  state['response']='invalid';page.get_by_role('button',name='Generate speech').click()
  expect(page.get_by_text('Server returned an invalid WAV file.',exact=False)).to_be_visible()
  old_url=page.locator('#download').get_attribute('href')
  state['response']='truncated';page.get_by_role('button',name='Generate speech').click()
  expect(page.get_by_text('Server returned an incomplete WAV file.',exact=False)).to_be_visible()
  assert page.locator('#download').get_attribute('href')==old_url
  expect(page.locator('#previousTake')).to_be_visible()
  for invalid, message in (
   ('short_chunk','Server returned an incomplete WAV chunk.'),
   ('no_audio','Server returned a WAV without playable audio.'),
   ('wrong_format','Server returned unsupported WAV audio.'),
  ):
   state['response']=invalid;page.get_by_role('button',name='Generate speech').click()
   expect(page.get_by_text(message,exact=False)).to_be_visible()
   assert page.locator('#download').get_attribute('href')==old_url
   expect(page.locator('#previousTake')).to_be_visible()
  state['response']='valid_extra_chunk';page.get_by_role('button',name='Generate speech').click()
  expect(page.get_by_text('Audio ready.')).to_be_visible()
  page.wait_for_function("document.getElementById('player').readyState >= 1")
  with page.expect_download() as padded:page.get_by_role('link',name='Download WAV').click()
  assert padded.value.path().read_bytes()==alternate_wav
  state['response']='valid';page.get_by_role('button',name='Generate speech').click()
  expect(page.get_by_text('Audio ready.')).to_be_visible()
  expect(page.locator('#previousTake')).to_be_hidden()
  assert page.locator('#download').get_attribute('href')!=old_url
  page.wait_for_function("document.getElementById('player').readyState >= 1")
  player=page.locator('#player')
  assert abs(player.evaluate('(audio) => audio.playbackRate')-1.08)<.0001
  fresh_url=page.locator('#download').get_attribute('href')
  assert page.evaluate("async () => { const audio = document.getElementById('player'); await audio.play(); document.getElementById('openStt').click(); return audio.paused; }"), 'TTS kept playing while hidden'
  page.get_by_role('button',name='Text to speech',exact=True).click()
  assert player.evaluate('(audio) => audio.paused')
  assert page.locator('#download').get_attribute('href')==fresh_url
  with page.expect_download() as d:page.get_by_role('link',name='Download WAV').click()
  assert d.value.path().read_bytes()==wav
  page.locator('#ttsText').fill('🙂'*4001)
  expect(page.locator('#audioMeta')).to_be_empty()
  expect(page.get_by_role('button',name='Generate speech')).to_be_disabled()
  page.get_by_role('button',name='Speech to text',exact=True).click()
  expect(page.get_by_text('Transcription engine not configured.')).to_be_visible()
  page.locator('#audioFile').set_input_files({'name':'sample.wav','mimeType':'audio/wav','buffer':wav})
  page.select_option('#sttLang','hinglish_in')
  page.get_by_role('button',name='Transcribe audio').click()
  expect(page.get_by_text('नमस्ते',exact=True)).to_be_visible()
  assert received[-1]['x-swarai-language']=='hinglish_in' and not errors,errors
  state.update(ready=False,flash=True);page.reload()
  expect(page.get_by_text('Local Flash preview',exact=False)).to_be_visible()
  expect(page.get_by_role('radio',name='Ahana Female · Candidate',exact=True)).to_be_visible()
  assert page.locator('#ttsLang option[value="auto"]').is_disabled()
  page.get_by_role('button',name='Try Hinglish').click()
  page.get_by_role('radio',name='Vaidehi Female · Candidate',exact=True).check()
  page.get_by_role('button',name='Generate speech').click()
  expect(page.get_by_text('Audio ready.')).to_be_visible()
  with page.expect_download() as first_preview:page.get_by_role('link',name='Download WAV').click()
  assert first_preview.value.suggested_filename=='swarai-preview-vaidehi-hinglish.wav'
  assert first_preview.value.path().read_bytes()==wav
  assert preview_sends==[{'text':'Please dispatch से पहले battery backup check कर लीजिए।','language':'hinglish_in','voice':'f2_female_professional'}]
  generate=page.get_by_role('button',name='Generate speech')
  editor=page.locator('#ttsText')
  hint=page.locator('#flashInputHint')
  editor.fill('Please dispatch se pehle battery backup check kar lijiye.')
  expect(page.get_by_role('link',name='Download WAV')).to_be_hidden()
  assert page.locator('#download').get_attribute('href') is None
  assert page.locator('#player').get_attribute('src') is None
  expect(generate).to_be_disabled()
  expect(hint).to_contain_text('Use both scripts for Hinglish.')
  expect(editor).to_have_attribute('aria-invalid','true')
  page.select_option('#ttsLang','hindi_in')
  expect(generate).to_be_disabled()
  expect(hint).to_contain_text('Use Devanagari for Hindi')
  editor.fill('आपका ऑर्डर तैयार है।')
  expect(generate).to_be_enabled()
  expect(hint).to_be_hidden()
  assert editor.get_attribute('aria-invalid') is None
  page.select_option('#ttsLang','english_in')
  expect(generate).to_be_disabled()
  expect(hint).to_contain_text('Use Latin letters for Indian English')
  editor.fill('Your order is ready.')
  expect(generate).to_be_enabled()
  editor.fill('🙂'*301)
  expect(generate).to_be_disabled()
  expect(hint).to_contain_text('Shorten the script to 300 characters or fewer.')
  editor.fill('\n' + 'a' * 300 + '   \n')
  expect(page.locator('#count')).to_have_text('300 / 300 characters')
  expect(generate).to_be_enabled()
  editor.fill('\n' + 'a' * 301 + '   \n')
  expect(page.locator('#count')).to_have_text('301 / 300 characters')
  expect(generate).to_be_disabled()
  editor.fill('Keep .5 mm clearance.')
  expect(generate).to_be_disabled()
  expect(hint).to_contain_text('Flash can read .5 as five.')
  expect(editor).to_have_value('Keep .5 mm clearance.')
  editor.fill('Keep 0.5 mm clearance.')
  expect(generate).to_be_enabled()
  page.select_option('#ttsLang','hinglish_in')
  editor.fill('Gap .५ mm रखें।')
  expect(generate).to_be_disabled()
  editor.fill('Gap ०.५ mm रखें।')
  expect(generate).to_be_enabled()
  page.select_option('#ttsLang','english_in')
  editor.fill('Set the offset to -5 mm.')
  expect(generate).to_be_disabled()
  expect(hint).to_contain_text('Spell out the negative measurement')
  expect(editor).to_have_value('Set the offset to -5 mm.')
  editor.fill('Set the offset to minus five millimeters.')
  expect(generate).to_be_enabled()
  page.select_option('#ttsLang','hinglish_in')
  editor.fill('Offset (−०.५ mm) रखिए।')
  expect(generate).to_be_disabled()
  editor.fill('Offset माइनस शून्य दशमलव पाँच millimeter रखिए।')
  expect(generate).to_be_enabled()
  page.select_option('#ttsLang','english_in')
  editor.fill('The gasket measures 1.5x2.5mm.')
  expect(generate).to_be_disabled()
  expect(hint).to_contain_text('Name each dimension and spell out the unit')
  expect(editor).to_have_value('The gasket measures 1.5x2.5mm.')
  editor.fill('Gasket size is 1.5*2.5 mm.')
  expect(generate).to_be_disabled()
  expect(hint).to_contain_text('Flash can lose the separator or the unit')
  expect(editor).to_have_value('Gasket size is 1.5*2.5 mm.')
  editor.fill('Length is 1.5 millimeters and width is 2.5 millimeters.')
  expect(generate).to_be_enabled()
  page.select_option('#ttsLang','hinglish_in')
  editor.fill('Gasket का size १.५ × २.५ mm है।')
  expect(generate).to_be_disabled()
  expect(hint).to_contain_text('Name each dimension and spell out the unit')
  editor.fill('Gasket का size (१.५ * २.५ MM) है।')
  expect(generate).to_be_disabled()
  expect(hint).to_contain_text('Flash can lose the separator or the unit')
  expect(editor).to_have_value('Gasket का size (१.५ * २.५ MM) है।')
  editor.fill('Gasket की लंबाई 1.5 मिलीमीटर और चौड़ाई 2.5 मिलीमीटर है।')
  expect(generate).to_be_enabled()
  page.select_option('#ttsLang','english_in')
  editor.fill('Stock code A1.5x2.5mm.')
  expect(generate).to_be_enabled()
  editor.fill('Stock code A1.5*2.5mm.')
  expect(generate).to_be_enabled()
  editor.fill('Order 15-50 pads.')
  expect(generate).to_be_disabled()
  expect(hint).to_contain_text('Spell out the range')
  expect(editor).to_have_value('Order 15-50 pads.')
  editor.fill('Order 15 to 50 pads.')
  expect(generate).to_be_enabled()
  editor.fill('Order 15–50 pads.')
  expect(generate).to_be_enabled()
  editor.fill('Reference P15-50.')
  expect(generate).to_be_enabled()
  page.select_option('#ttsLang','hinglish_in')
  editor.fill('15-50 pads का order दीजिए।')
  expect(generate).to_be_disabled()
  expect(hint).to_contain_text('Spell out the range')
  editor.fill('15 से 50 pads का order दीजिए।')
  expect(generate).to_be_enabled()
  page.select_option('#ttsLang','english_in')
  editor.fill('Delivery is on 31/02/2027.')
  expect(generate).to_be_disabled()
  expect(hint).to_contain_text('This calendar date is invalid')
  expect(editor).to_have_value('Delivery is on 31/02/2027.')
  editor.fill('Dispatch is scheduled for 31/02/27.')
  expect(generate).to_be_disabled()
  expect(hint).to_contain_text('This calendar date is invalid')
  expect(editor).to_have_value('Dispatch is scheduled for 31/02/27.')
  editor.fill('Dispatch is scheduled for 06/07/27.')
  expect(generate).to_be_enabled()
  editor.fill('Delivery is on 2028-02-29.')
  expect(generate).to_be_enabled()
  page.select_option('#ttsLang','hinglish_in')
  editor.fill('Delivery २९/०२/२०२७ को है।')
  expect(generate).to_be_disabled()
  expect(hint).to_contain_text('This calendar date is invalid')
  editor.fill('Dispatch २९/०२/२७ को होगा।')
  expect(generate).to_be_disabled()
  expect(hint).to_contain_text('This calendar date is invalid')
  editor.fill('Dispatch २९/०२/०० को होगा।')
  expect(generate).to_be_enabled()
  editor.fill('Delivery २९/०२/२०२८ को है।')
  expect(generate).to_be_enabled()
  page.select_option('#ttsLang','english_in')
  editor.fill('Part ABC-2027-02-29.')
  expect(generate).to_be_enabled()
  for mode, text in (
      ('english_in', 'Main power on mat kijiye.'),
      ('hinglish_in', 'Packing से पहले main power on MAT\u202FKARO।'),
  ):
    page.select_option('#ttsLang', mode)
    editor.fill(text)
    expect(generate).to_be_disabled()
    expect(hint).to_contain_text('Flash can misread Roman Hindi instructions')
    expect(editor).to_have_value(text)
  editor.fill('Packing से पहले main power on मत कीजिए।')
  expect(generate).to_be_enabled()
  page.select_option('#ttsLang','english_in')
  for text in ('Keep the mat on the floor.', 'Part MAT-KARO-17.', 'Replace the mat. Karo can collect it.'):
    editor.fill(text)
    expect(generate).to_be_enabled()
  editor.fill('The total is ₹12\u202f500 including GST.')
  expect(generate).to_be_disabled()
  expect(hint).to_contain_text('Flash can split a rupee amount')
  expect(editor).to_have_value('The total is ₹12\u202f500 including GST.')
  editor.fill('The total is ₹12,500 including GST.')
  expect(generate).to_be_enabled()
  editor.fill('The total is ₹\u00a012500 including GST.')
  expect(generate).to_be_enabled()
  page.select_option('#ttsLang','hinglish_in')
  editor.fill('Total ₹१\u00a0२५\u202f००० है, GST शामिल है।')
  expect(generate).to_be_disabled()
  expect(hint).to_contain_text('Confirm the amount')
  editor.fill('Total ₹१,२५,००० है, GST शामिल है।')
  expect(generate).to_be_enabled()
  page.select_option('#ttsLang','english_in')
  editor.fill('The quote is ₹1.5L.')
  expect(generate).to_be_disabled()
  expect(hint).to_contain_text('Write the full rupee amount')
  expect(editor).to_have_value('The quote is ₹1.5L.')
  editor.fill('The quote is ₹75K.')
  expect(generate).to_be_enabled()
  editor.fill('The tank holds 1.5 L.')
  expect(generate).to_be_enabled()
  page.select_option('#ttsLang','hinglish_in')
  editor.fill('Quotation ₹७५ k है।')
  expect(generate).to_be_disabled()
  editor.fill('Quotation ₹75,000 है।')
  expect(generate).to_be_enabled()
  page.select_option('#ttsLang','english_in')
  editor.fill('The total is ₹250.05.50.')
  expect(generate).to_be_disabled()
  expect(hint).to_contain_text('use one decimal point')
  expect(editor).to_have_value('The total is ₹250.05.50.')
  editor.fill('The total is ₹250.05. Next item: 50 caps.')
  expect(generate).to_be_enabled()
  page.select_option('#ttsLang','hinglish_in')
  editor.fill('Invoice का total ₹२५०.०५.५० है।')
  expect(generate).to_be_disabled()
  editor.fill('Invoice का total ₹२५०.०५ है।')
  expect(generate).to_be_enabled()
  page.select_option('#ttsLang','english_in')
  editor.fill('The quote is ₹12,50.')
  expect(generate).to_be_disabled()
  expect(hint).to_contain_text('Check the commas in the rupee amount.')
  expect(editor).to_have_value('The quote is ₹12,50.')
  editor.fill('The quote is ₹1,250, ready today.')
  expect(generate).to_be_enabled()
  editor.fill('The quote is ₹1,500,000.')
  expect(generate).to_be_enabled()
  page.select_option('#ttsLang','hinglish_in')
  editor.fill('Quotation ₹१,५०,०० है।')
  expect(generate).to_be_disabled()
  editor.fill('Quotation ₹१,५०,००० है।')
  expect(generate).to_be_enabled()
  page.select_option('#ttsLang','english_in')
  editor.fill('The pickup is Friday at 24:00.')
  expect(generate).to_be_disabled()
  expect(hint).to_contain_text('Spell out midnight and which day ends')
  expect(editor).to_have_value('The pickup is Friday at 24:00.')
  editor.fill('The pickup is at midnight, at the end of Friday.')
  expect(generate).to_be_enabled()
  editor.fill('The pickup is at 00:00.')
  expect(generate).to_be_enabled()
  editor.fill('The pickup is at 12:00 PM.')
  expect(generate).to_be_enabled()
  editor.fill('Read code R24:00B, not timecode 06:24:00.')
  expect(generate).to_be_enabled()
  page.select_option('#ttsLang','hinglish_in')
  editor.fill('Pickup शुक्रवार (२४:००) है।')
  expect(generate).to_be_disabled()
  editor.fill('Pickup शुक्रवार ख़त्म होने पर, रात बारह बजे है।')
  expect(generate).to_be_enabled()
  page.select_option('#ttsLang','english_in')
  editor.fill('Please ship code АB017.')
  expect(generate).to_be_disabled()
  expect(hint).to_contain_text('Rewrite the unsupported words without changing their meaning.')
  editor.fill('Please ship code AB017 for ₹१८७५०.')
  expect(generate).to_be_enabled()
  page.select_option('#ttsLang','hinglish_in')
  editor.fill('Please dispatch نہ करें।')
  expect(generate).to_be_disabled()
  expect(hint).to_contain_text('The Flash preview supports A–Z and Devanagari letters only.')
  expect(editor).to_have_attribute('aria-invalid','true')
  editor.fill('Please dispatch मत करें।')
  expect(generate).to_be_enabled()
  page.select_option('#ttsLang','english_in')
  assert len(preview_sends)==1 and not errors,errors
  name_sample='Please call ख़ाँ before dispatch.'
  editor.fill(name_sample)
  expect(generate).to_be_disabled()
  page.select_option('#ttsLang','hinglish_in')
  expect(generate).to_be_enabled()
  editor.fill('Call: १२३')
  expect(generate).to_be_disabled()
  editor.fill(name_sample)
  generate.click()
  expect(page.get_by_role('link',name='Download WAV')).to_be_visible()
  assert preview_sends[-1]['text']==name_sample
  page.get_by_role('radio',name='Ahana Female · Candidate',exact=True).check()
  expect(page.get_by_role('link',name='Download WAV')).to_be_hidden()
  generate.click()
  expect(page.get_by_role('link',name='Download WAV')).to_be_visible()
  page.select_option('#ttsLang','hindi_in')
  expect(page.get_by_role('link',name='Download WAV')).to_be_hidden()
  page.select_option('#ttsLang','hinglish_in')
  state['response']='change_while_pending'
  generate.click()
  expect(page.get_by_text('Script, language or voice changed.',exact=False)).to_be_visible()
  expect(page.get_by_role('link',name='Download WAV')).to_be_hidden()
  expect(editor).to_have_value('Please quotation भेज दीजिए।')
  expect(generate).to_be_enabled()
  assert len(preview_sends)==4 and not errors,errors
  state.update(response='valid')
  generate.click()
  take=page.get_by_role('link',name='Download WAV')
  expect(take).to_be_visible()
  original=take.get_attribute('href')
  state['response']='disconnected'
  count_before=len(preview_sends)
  generate.click()
  expect(page.get_by_text('Speech connection lost',exact=True)).to_be_visible(timeout=3000)
  expect(generate).to_be_disabled()
  expect(take).to_have_attribute('href',original)
  assert len(preview_sends)==count_before+1
  state['response']='valid'
  page.get_by_role('button',name='Recheck speech connection').click()
  expect(generate).to_be_enabled()
  expect(editor).to_have_value('Please quotation भेज दीजिए।')
  expect(take).to_have_attribute('href',original)
  assert len(preview_sends)==count_before+1
  generate.click()
  expect(page.get_by_text('Audio ready.')).to_be_visible()
  original=take.get_attribute('href')
  assert len(preview_sends)==count_before+2
  page.get_by_text('Engine information',exact=True).click()
  restart=page.get_by_role('button',name='Check engine again')
  draft='Please quotation भेज दीजिए।'
  for invalid_health in ('partial','wrong_service','wrong_type','inconsistent'):
   state['invalid_health']=invalid_health
   restart.click()
   expect(page.locator('#details')).to_contain_text('engine status response was incomplete or inconsistent')
   expect(editor).to_have_value(draft)
   expect(generate).to_be_disabled()
   expect(take).to_have_attribute('href',original)
   expect(page.get_by_role('radio',name='Ahana Female · Candidate',exact=True)).to_be_visible()
  state.pop('invalid_health')
  restart.click()
  expect(generate).to_be_enabled()
  expect(take).to_have_attribute('href',original)
  state['offline']=True
  restart.click()
  expect(page.get_by_text('API unavailable',exact=True)).to_be_visible()
  expect(editor).to_have_value(draft)
  expect(generate).to_be_disabled()
  expect(take).to_be_visible()
  expect(take).to_have_attribute('href',original)
  with page.expect_download() as offline_download:
   take.click()
  assert offline_download.value.path().read_bytes()==wav
  expect(page.get_by_role('radio',name='Ahana Female · Candidate',exact=True)).to_be_visible()
  state['offline']=False
  restart.click()
  expect(generate).to_be_enabled()
  expect(take).to_have_attribute('href',original)
  state.update(offline=True,flash=False)
  restart.click()
  expect(page.get_by_text('API unavailable',exact=True)).to_be_visible()
  expect(take).to_have_attribute('href',original)
  state['offline']=False
  restart.click()
  expect(take).to_be_hidden()
  expect(page.get_by_text('API online',exact=True)).to_be_visible()
  expect(page.get_by_role('radio',name='Female Natural Warm · Conversational')).to_be_visible()
  expect(generate).to_be_disabled()
  expect(editor).to_have_value(draft)
  state['flash']=True
  restart.click()
  expect(page.get_by_text('Local Flash preview',exact=False)).to_be_visible()
  expect(editor).to_have_value(draft)
  generate.click()
  expect(page.get_by_role('link',name='Download WAV')).to_be_visible()
  # Hold the browser request before it reaches the fixture server.
  page.evaluate("""() => {
    const send = window.fetch.bind(window);
    window.fetch = (url, options) => {
      if (!window.testHoldSpeech || url !== '/v1/audio/speech/flash-preview') return send(url, options);
      window.testHoldSpeech = false;
      return new Promise((resolve, reject) => {
        options.signal.addEventListener('abort', () => reject(options.signal.reason), { once: true });
        window.testReleaseSpeech = () => resolve(send(url, options));
      });
    };
  }""")
  original=take.get_attribute('href')
  key_sends=len(preview_sends)
  wait=page.get_by_role('button',name='Stop waiting',exact=True)
  page.evaluate("window.testHoldSpeech = true")
  generate.focus()
  page.keyboard.press('Enter')
  expect(wait).to_be_focused()
  page.keyboard.press('Enter')
  expect(page.get_by_text('Stopped waiting in this browser.',exact=False)).to_be_visible()
  expect(wait).to_be_hidden()
  expect(generate).to_be_focused()
  expect(editor).to_have_value(draft)
  expect(take).to_have_attribute('href',original)
  assert len(preview_sends)==key_sends
  page.evaluate("window.testHoldSpeech = true")
  page.keyboard.press('Enter')
  expect(wait).to_be_focused()
  page.evaluate("window.testReleaseSpeech()")
  expect(page.get_by_text('Audio ready.',exact=True)).to_be_visible()
  expect(generate).to_be_focused()
  assert len(preview_sends)==key_sends+1
  page.evaluate("window.testHoldSpeech = true")
  page.keyboard.press('Enter')
  expect(wait).to_be_focused()
  editor.focus()
  page.evaluate("window.testReleaseSpeech()")
  expect(page.get_by_text('Audio ready.',exact=True)).to_be_visible()
  expect(editor).to_be_focused()
  assert len(preview_sends)==key_sends+2
  state.update(flash=False,ready=True)
  restart.click()
  expect(page.get_by_text('Four-voice engine configured.')).to_be_visible()
  expect(page.get_by_role('link',name='Download WAV')).to_be_hidden()
  expect(editor).to_have_value(draft)
  assert not errors,errors
  print(width,'px: Flash script guidance, production separation, WAV/playback and STT upload passed')
  page.close()
