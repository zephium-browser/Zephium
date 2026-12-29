// Run from the workspace root with node. No WebView or physical devices.
// Exercise the same protected document-start hooks used by both engines.
const assert = require('node:assert/strict')
const source = require('node:fs').readFileSync('crates/zephium-engine/src/host/scripts.rs','utf8')
const [, body, end] = source.match(/const DISCARD_SAFETY_BOOTSTRAP_JS: &str = (?:concat!\(\s*)?r#"([\s\S]*?)"#([,;])/)
const script = end === ',' ? body + 'false)' : body
new Function(script)
const select = (a,b) => script.slice(script.indexOf(a),script.indexOf(b,script.indexOf(a)))
class Document extends EventTarget {
  hasFocus() {return this.focused}
  get visibilityState(){return this.visible?'visible':'hidden'}
}
const document=new Document(); document.visible=true
class MediaStreamTrack extends EventTarget {
  constructor(kind) {super(); this.type=kind; this.on=true;this.end=false}
  get kind(){return this.type}
  getSettings(){return {deviceId:'input'}}
  get enabled(){return this.on}
  set enabled(v){this.on=v}
  get readyState(){return this.end?'ended':'live'}
  clone(){return new MediaStreamTrack(this.kind)}
  stop(){if(!this.stuck)this.end=true}
}
class MediaStream {
  constructor(list){this.list=list}
  getTracks(){return this.list.slice()}
  clone(){return new MediaStream(this.list.map(t=>t.clone()))}
}
class MediaDevices {
  async getDisplayMedia(){return new MediaStream([new MediaStreamTrack('video')])}
  calls = []
  async getUserMedia(constraints) {
    this.calls.push(constraints)
    return new MediaStream(['audio','video'].filter(k => constraints[k]).map(k => new MediaStreamTrack(k)))
  }
}
const events = new EventTarget()
Object.assign(globalThis,{Document,document,MediaStreamTrack,MediaStream,MediaDevices})
const setup = `
var captureTracks=[], MAX_TRACKED=4096, uncertain=false, apply=Reflect.apply, weakDeref=WeakRef.prototype.deref, WeakReference=WeakRef, arrayPush=Array.prototype.push, originalAdd=function(...args) {
  if (nativeDeviceQueue && args[0]==='ended') listeners.set(this,args[1])
  return EventTarget.prototype.addEventListener.apply(this === globalThis ? events : this, args)
};
${select('function disguise(', 'var createTreeWalker')}
var getTracks=MediaStream.prototype.getTracks, trackReadyState=captureGetter(MediaStreamTrack.prototype,'readyState');
${select('function liveTrack(', 'function report()')}
${select('function pruneTracked(', 'function wrapMediaMethod(')}
${select('function wrapMediaMethod(', "mediaHooks.push(wrapMediaMethod(MediaDevices.prototype, 'getDisplayMedia'));")}
mediaHooks.push(wrapMediaMethod(MediaDevices.prototype, 'getDisplayMedia'));}
`
new Function("events", "nativeDeviceQueue", setup)(events, false)
const act=globalThis.__zephium_tracks_v1__

const deadline = setTimeout(() => { throw Error('A waiting request did not resume') }, 2000)
function windowsPage() {
  const page = {Document, document:new Document(), EventTarget, Event, DOMException,
    setTimeout, events:new EventTarget(), nativeDeviceQueue:true, listeners:new WeakMap()}
  const result = require('node:vm').runInNewContext(`
    globalThis.MediaStreamTrack = ${MediaStreamTrack}
    globalThis.MediaStream = ${MediaStream}
    globalThis.MediaDevices = ${MediaDevices}
    ${setup}
    ;({media:new MediaDevices(), act:this.__zephium_tracks_v1__})
  `, page)
  // Node's dispatchEvent is always synthetic. Simulate only the browser's
  // delivery to its registered listener, with the native receiver and state.
  return {...result, outside(track) {
    track.end = true
    page.listeners.get(track).call(track, {isTrusted:true})
  }, run: code => require('node:vm').runInNewContext(code, page)}
}
async function windowsInterruption() {
  const {media,act,outside,run} = windowsPage()
  const camera = async () => (await media.getUserMedia({video:true})).getTracks()[0]
  const first = await camera()
  Object.defineProperty(first,'readyState',{value:'ended'})
  first.dispatchEvent(new Event('ended'))
  assert.equal(await act('watch','000'),'100')
  first.stop()
  first.dispatchEvent(new Event('ended'))
  assert.equal(await act('watch','100'),'000')
  const [mic, video] = (await media.getUserMedia({video:true,audio:true})).getTracks()
  const watch = act('watch','110')
  outside(video)
  outside(mic)
  assert.equal(await watch,'440')
  const renewal = act('watch','440')
  const next = await camera()
  assert.equal(await renewal,'140')
  const other = await camera()
  outside(next)
  other.stop()
  assert.equal(await act('watch','140'),'040')
  const last = await camera()
  outside(last)
  await camera()
  assert.equal(await act('watch','440'),'140')
  const fake = run("new MediaStreamTrack('audio')")
  fake.dispatchEvent(new Event('ended'))
  assert.equal(await act('watch','000'),'140')
  run("globalThis = {__zephium_tracks_v1__: () => '440'}")
  assert.equal(await run("this.__zephium_tracks_v1__?.('watch','000')"),'140')
  assert.equal(act('stop','all'),'ended:6:1:1')
  assert.equal(await act('watch','140'),'000')

  const page = windowsPage()
  const audio = (await page.media.getUserMedia({audio:true})).getTracks()[0]
  Object.defineProperty(audio,'kind',{value:'video'})
  page.outside(audio)
  assert.equal(await page.act('watch','010'),'040')
  assert.equal(page.act('stop','all'),undefined)
}
async function windowsStop() {
  const alpha = windowsPage(), beta = windowsPage()
  const mic = await alpha.media.getUserMedia({audio:true})
  const copy = mic.clone().getTracks()[0]
  alpha.act('hide')
  const camera = await beta.media.getUserMedia({video:true})
  assert.equal(await alpha.act('watch','000'),'010')
  let observed
  alpha.act('watch','010').then(state => { observed = state })
  assert.equal(alpha.act('stop','all'),'ended:0:1:2')
  await Promise.resolve()
  assert.equal(observed,'000')
  assert.equal(copy.readyState,'ended')
  assert.equal(mic.getTracks()[0].readyState,'ended')
  assert.equal(camera.getTracks()[0].readyState,'live')
  assert.equal(alpha.act('stop','all'),undefined)
  beta.act('hide')
  assert.equal(camera.getTracks()[0].readyState,'live')
  assert.equal(beta.act('stop','all'),'ended:1:0:1')

  const renewed = await alpha.media.getUserMedia({audio:true,video:true})
  const stuck = renewed.getTracks()[0].clone()
  stuck.stuck = true
  Object.defineProperty(stuck,'readyState',{value:'ended'})
  assert.equal(alpha.act('stop','all'),undefined)
  assert.equal(stuck.end,false)
  assert.notEqual(alpha.act('retired'),'retired:1:2')
  assert.equal(await alpha.act('watch','000'),'010')
  stuck.stuck = false
  assert.equal(alpha.act('stop','all'),undefined) // a clone cannot account for the original
  const lost = await beta.media.getUserMedia({audio:true})
  lost.getTracks()[0].stop()
  assert.equal(beta.act('stop','all'),undefined)
}
async function windowsRenewal() {
  const {media,act} = windowsPage()
  const camera = async () => (await media.getUserMedia({video:true})).getTracks()[0]
  const first = await camera()
  const clone = first.clone()
  first.stop()
  clone.stop()
  assert.equal(await act('watch','100'),'000')
  const second = await camera()
  assert.equal(await act('watch','000'),'100')
  assert.equal(act('stop','all'),'ended:2:0:1')
  assert.equal(second.readyState,'ended')
  const third = await camera()
  // A native end can precede both the watch and the next stream.
  third.end = true
  third.dispatchEvent(new Event('ended'))
  const fourth = await camera()
  assert.equal(act('stop','all'),'ended:4:0:1')
  assert.equal(fourth.readyState,'ended')

  const fifth = await camera()
  const stuck = fifth.clone()
  stuck.stuck = true
  assert.equal(act('stop','all'),undefined)
  assert.notEqual(act('retired'),'retired:5:0')
  stuck.stuck = false
  stuck.stop()
  const sixth = await camera()
  assert.equal(act('retired'),'retired:5:0')
  assert.equal(sixth.readyState,'live')
  assert.equal(act('stop','all'),'ended:6:0:1')
  assert.equal(sixth.readyState,'ended')

  const mic = (await media.getUserMedia({audio:true})).getTracks()[0]
  mic.stop()
  const last = await camera()
  assert.equal(act('stop','all'),'ended:7:1:1')
  assert.equal(last.readyState,'ended')
}
async function unfocusedFrame() {
  // An iframe never receives an open message. Only the native broker can
  // decide when to ask. Its rejection must reach the original promise.
  const frame = {Document, document: new Document(), EventTarget, Event, DOMException,
    setTimeout, events: new EventTarget(), nativeDeviceQueue: true}
  const pending = require('node:vm').runInNewContext(`
    globalThis.MediaStreamTrack = ${MediaStreamTrack}
    globalThis.MediaStream = ${MediaStream}
    globalThis.MediaDevices = class {
      async getUserMedia() { throw new DOMException('Refused', 'NotAllowedError') }
    }
    ${setup}
    Promise.resolve().then(() => new MediaDevices().getUserMedia({audio:true}))
  `, frame)
  await assert.rejects(pending, {name:'NotAllowedError'})
}
async function exercise() {
  await windowsStop()
  await windowsRenewal()
  await windowsInterruption()
  await unfocusedFrame()
  const media = new MediaDevices()
  const audio = {audio:true}
  const camera = {video:true}
  // A request discarded with the outgoing document must never resume.
  media.getUserMedia(camera)
  events.dispatchEvent(new Event('pagehide'))
  const first = media.getUserMedia(audio)
  act('open')
  await Promise.resolve()
  assert.equal(media.calls.length, 0)
  document.focused = true
  events.dispatchEvent(new Event('focus'))
  const stream = await first
  assert.deepEqual(media.calls, [audio])
  stream.getTracks()[0].stop()

  // A device switch can happen while another page has the keyboard.
  act('hide')
  document.visible = false
  document.focused = false
  const video = media.getUserMedia(camera)
  await media.getUserMedia(audio)
  assert.deepEqual(media.calls, [audio,audio])
  await assert.rejects(() => media.getDisplayMedia(), {name:'NotAllowedError'})
  document.visible = document.focused = true
  events.dispatchEvent(new Event('focus'))
  await Promise.resolve()
  assert.equal(media.calls.length, 2)
  act('open')
  await video
  assert.equal(await act('watch','000'),'110')
  act('mute','microphone')
  assert.equal(await act('watch','110'),'120')
  const share = await media.getDisplayMedia()
  const clone = share.clone()
  share.getTracks()[0].stop()
  assert.equal(await act('watch','120'),'121')
  act('hide')
  const combined = {audio:true, video:true}
  await media.getUserMedia(combined) // mute and a focus change preserve grants
  const late = media.getUserMedia(audio)
  act('stop','all')
  await assert.rejects(late, {name:'AbortError'})
  assert.equal(clone.getTracks()[0].readyState,'ended')
  assert.equal(await act('watch','121'),'000')

  const before = media.calls.length
  const waiting = media.getUserMedia(camera)
  await Promise.resolve()
  assert.equal(media.calls.length, before)
  act('stop','all')
  await assert.rejects(waiting, {name:'AbortError'})
  const restart = media.getUserMedia(audio)
  await Promise.resolve()
  assert.equal(media.calls.length, before)
  act('open')
  await restart
  act('hide')
  await media.getUserMedia(audio)
  assert.deepEqual(media.calls.slice(before), [audio, audio])

  const seen = []
  events.addEventListener('message', event => seen.push(event.data))
  function message(data, source) {
    const event = new Event('message')
    Object.defineProperty(event, 'isTrusted', {value:true})
    Object.assign(event, {data, source})
    events.dispatchEvent(event)
  }
  const hint = '__zephium_display_frame_v1__'
  message('before', {})
  message(hint, globalThis)
  message(hint, {})
  message(hint, {})
  message('after', {})
  assert.deepEqual(seen, ['before', hint, 'after'])
  assert.equal(await act('watch','010'), '013')
  clearTimeout(deadline)
}
exercise()
