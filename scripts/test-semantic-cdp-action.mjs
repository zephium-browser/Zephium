import { readFileSync } from "node:fs";
import { strict as assert } from "node:assert";
import { runInNewContext } from "node:vm";
import { parse } from "acorn";

const source=readFileSync(new URL("../crates/zephium-agentic/assets/semantic-runtime-v1.js",import.meta.url),"utf8");
const runtimeContract = readFileSync(new URL("../crates/zephium-agentic/src/semantic_runtime.rs", import.meta.url), "utf8");
const sourceLimit = runtimeContract.match(/pub const MAX_SEMANTIC_RUNTIME_SOURCE_BYTES: usize = (\d+) \* 1024;/);
assert.ok(sourceLimit, "native install budget is declared in Rust");
assert.ok(Buffer.byteLength(source) <= Number(sourceLimit[1]) * 1024, "fixed source respects its declared native install budget");
const ast=parse(source,{ecmaVersion:"latest"});
const declarations=ast.body[0].expression.callee.body.body;
const names=new Set(["cdpKey","startCdpInputs","nextCdpAction","guardedCdpInputs","cdpRichSelectionInside","runRichFill","cdpAncestry"]);
const helpers=declarations.filter(node=>node.type==="FunctionDeclaration" && names.has(node.id.name)).map(node=>source.slice(node.start,node.end)).join("\n");
assert.equal(declarations.filter(node=>node.type==="FunctionDeclaration" && names.has(node.id.name)).length,names.size);

function harness() {
  const listeners=new Map();
  const context={listeners,JSON,Promise,apply:Reflect.apply,jsonStringify:JSON.stringify,promiseThen:Promise.prototype.then,busy:true,pendingCdpAction:null,
    actionFault:code=>`E2:${code}`,document:{},eventTargetGetter:function(){return this.target;},eventComposedPath:null,
    read:(getter,receiver)=>Reflect.apply(getter,receiver,[]),composedContains:(target,recipient)=>target===recipient,
    eventPreventDefault:function(){this.prevented=true;},eventStopImmediatePropagation:function(){this.stopped=true;},
    eventTargetAddEventListener:function(name,callback){listeners.set(name,callback);},
    eventTargetRemoveEventListener:function(name){listeners.delete(name);},
  };
  runInNewContext(helpers,context);
  return context;
}

{
  const h=harness(); let finished=0;let cleaned=0;
  const steps=[{k:"text",p:{text:"exact private text"}},{k:"key",p:{type:"keyUp"}}];
  const first=h.startCdpInputs({a:17},steps,()=>true,()=>{finished++;return "terminal";},()=>cleaned++);
  assert.equal(JSON.parse(first.slice(3)).i,0);
  assert.equal(h.nextCdpAction(17,0,false),"E2:invalid_request");
  assert.equal(h.nextCdpAction(18,1,false),"E2:invalid_request");
  assert.equal(JSON.parse(h.nextCdpAction(17,1,false).slice(3)).i,1);
  assert.equal(h.nextCdpAction(17,2,false),"terminal");
  assert.equal(h.nextCdpAction(17,2,false),"E2:invalid_request");
  assert.equal(finished,1);assert.equal(cleaned,1);assert.equal(h.busy,false);
}

for (const abort of [false,true]) {
  const h=harness();let unchanged=true;let finished=0;let cleaned=0;
  h.startCdpInputs({a:17},[{k:"text",p:{text:"first"}},{k:"text",p:{text:"second"}}],()=>unchanged,()=>finished++,()=>cleaned++);
  unchanged=abort;
  assert.equal(h.nextCdpAction(17,1,abort),"E2:applied_unverified_beforeinput_revalidation");
  assert.equal(finished,0);assert.equal(cleaned,1);assert.equal(h.pendingCdpAction,null);assert.equal(h.busy,false);
}

{
  const h=harness();const target={};const replacement={};let finished=0;
  h.guardedCdpInputs({a:17,k:"click"},target,[{k:"mouse",p:{}},{k:"mouse",p:{}}],()=>true,()=>finished++);
  const event={target:replacement};h.listeners.get("pointerdown")(event);
  assert.equal(event.prevented,true);assert.equal(event.stopped,true);
  assert.equal(h.nextCdpAction(17,1,false),"E2:applied_unverified_beforeinput_revalidation");
  assert.equal(finished,0);assert.equal(h.listeners.size,0);
}

{
  const h=harness();const target={};let changed=false;let finished=0;
  const validate=started=>started || !changed;
  h.guardedCdpInputs({a:17,k:"press"},target,[{k:"key",p:{}},{k:"key",p:{}}],validate,()=>{finished++;return "terminal";});
  h.listeners.get("keydown")({target});
  changed=true; // An admitted Enter handler may send and clear its draft.
  assert.equal(JSON.parse(h.nextCdpAction(17,1,false).slice(3)).i,1);
  h.listeners.get("keyup")({target});
  assert.equal(h.nextCdpAction(17,2,false),"terminal");
  assert.equal(finished,1);assert.equal(h.listeners.size,0);
}

// Extracted production rich-fill recipe: focus alone is insufficient when an
// asynchronous page changes Selection before the next native input callback.
for (const phase of ["between_steps", "beforeinput_recipient"]) {
  const h=harness();const target={};const decoy={};const selection={};const callbacks=new Map();let finished=0;
  Object.assign(h,{
    cdpPreparing:true,documentExecCommand:()=>{throw Error("native must not execCommand");},
    htmlElementFocus:function(){h.document.active=this;},documentGetSelection:()=>selection,
    documentCreateRange:()=>({}),rangeSelectNodeContents:function(node){this.target=node;},
    selectionRemoveAllRanges:()=>{},selectionAddRange:function(range){this.anchor=range.target;this.focus=range.target;},
    documentActiveGetter:function(){return this.active;},selectionAnchorGetter:function(){return this.anchor;},selectionFocusGetter:function(){return this.focus;},
    nodeChildNodesGetter:()=>[],listLength:list=>list.length,listItem:(list,index)=>list[index],
    stringSplit:String.prototype.split,rangeSetStart:null,rangeSetEnd:null,
    eventTargetAddEventListener:function(name,callback){callbacks.set(this===target ? "target" : "global",callback);},
    eventTargetRemoveEventListener:function(){callbacks.delete(this===target ? "target" : "global");},
  });
  assert.ok(h.runRichFill(target,"first\nsecond",()=>true,()=>true,result=>{finished++;return result;},{a:17}).startsWith("P2:"));
  assert.equal(h.document.active,target);
  if (phase==="between_steps") {
    selection.anchor=decoy;selection.focus=decoy;
  } else {
    // Even a valid selection must not authorize a beforeinput on a decoy.
    const event={target:decoy};callbacks.get("global")(event);
    assert.equal(event.prevented,true);assert.equal(event.stopped,true);
  }
  assert.equal(h.nextCdpAction(17,1,false),"E2:applied_unverified_beforeinput_revalidation");
  assert.equal(finished,0);assert.equal(callbacks.size,0);assert.equal(h.pendingCdpAction,null);
}

{
  const h=harness();const host={parent:h.document};const root={host,type:11,parent:null};const target={parent:root,root,connected:true};host.shadow=root;
  Object.assign(h,{MAX_TREE_DEPTH:32,nodeType:node=>node.type||1,
    nodeParentGetter:function(){return this.parent??null;},nodeConnectedGetter:function(){return this.connected;},
    nodeGetRoot:function(){return this.root;},shadowHostGetter:function(){return this.host;},elementShadowGetter:function(){return this.shadow;}});
  const guard=h.cdpAncestry(target);assert.equal(typeof guard,"function");assert.equal(guard(),true);
  host.shadow={};assert.equal(guard(),false);assert.equal(h.cdpAncestry(target),null);
  host.shadow=root;host.parent={};assert.equal(guard(),false);
}


{
  const h=harness();
  const enter=["Enter","Enter",13];
  assert.deepEqual(JSON.parse(JSON.stringify(h.cdpKey(enter,false).p)),{
    type:"keyDown",key:"Enter",code:"Enter",windowsVirtualKeyCode:13,modifiers:0,text:"\r",unmodifiedText:"\r"
  });
  assert.equal("text" in h.cdpKey(enter,true).p,false);
  assert.equal("unmodifiedText" in h.cdpKey(["Escape","Escape",27],false).p,false);
  const target={};const replacement={};let finished=0;
  h.guardedCdpInputs({a:17,k:"press"},target,[h.cdpKey(enter,false),h.cdpKey(enter,true)],()=>true,()=>finished++);
  h.listeners.get("keydown")({target});
  const event={target:replacement};h.listeners.get("keypress")(event);
  assert.equal(event.prevented,true);assert.equal(event.stopped,true);
  assert.equal(h.nextCdpAction(17,1,false),"E2:applied_unverified_beforeinput_revalidation");
  assert.equal(finished,0);assert.equal(h.listeners.size,0);
}
console.log("Semantic CDP action contracts passed: exact terminal, no replay, revocation, recipient replacement, selection drift, open-root binding and cleanup.");

// Exercise the production discard monitor's tracking hooks with native-shaped
// audio/capture objects. Terminal objects remain strongly reachable by the
// fixture, so this proves pruning rather than depending on garbage collection.
// Windows also keeps count of its device tracks, so both ways are followed.
for (const nativeDeviceQueue of [false, true]) {
  const rust = readFileSync(new URL("../crates/zephium-engine/src/host/scripts.rs", import.meta.url), "utf8");
  const bootstrap = rust.match(/const DISCARD_SAFETY_BOOTSTRAP_JS: &str = concat!\(\s*r#"([\s\S]*?)"#,/)[1] + `${nativeDeviceQueue})`;
  const body = parse(bootstrap, {ecmaVersion:"latest"}).body[0].expression.callee.body.body;
  const wanted = new Set(["pruneTracked", "rememberTracked", "endedTrack", "closedContext", "rememberTrack", "changedTrack", "trackEnded", "observeStream", "wrapAudioConstructor", "liveTrack"]);
  const found = body.filter(node => node.type === "FunctionDeclaration" && wanted.has(node.id.name));
  assert.equal(found.length,wanted.size,"every tracking hook is in the script");
  const hooks = found.map(node => bootstrap.slice(node.start,node.end)).join("\n");
  class AudioContext { state = "running"; }
  const h = {nativeDeviceQueue, interrupted:0, lostTrack:false, endedCameras:0, endedMicrophones:0,
    deviceTracks:new WeakSet(), inputs:new WeakSet(), settings:null, owns:Object.hasOwn, trackKind:function(){return this.kind;},
    addOriginal:WeakSet.prototype.add, removeOriginal:WeakSet.prototype.delete, apply:Reflect.apply, construct:Reflect.construct, WeakReference:WeakRef, weakDeref:WeakRef.prototype.deref,
    arrayPush:Array.prototype.push, audioContexts: hooks.includes("function rememberTracked(") ? [] : new Set(), captureTracks: hooks.includes("function rememberTracked(") ? [] : new Set(), MAX_TRACKED:4096, uncertain:false, audioHooks:[],
    AudioContext, contextState:function(){return this.state;}, trackReadyState:function(){return this.readyState;},
    sources:new WeakMap(), notifyTracks:null, wakeTracks:null, originalAdd:function(name){this.heard=(this.heard??[]).concat(name);},
    callGetter:(getter,value)=>Reflect.apply(getter,value,[]), getTracks:function(){return this.tracks;}};
  runInNewContext(hooks, h);
  const size = list => list instanceof Set ? list.size : list.length;
  h.wrapAudioConstructor("AudioContext");
  const retained = [];
  for (let i=0; i<5000; i++) {
    const context = new h.AudioContext();
    const track = {readyState:"live"};
    h.observeStream({tracks:[track,track]});
    assert.equal(size(h.audioContexts),1);
    assert.equal(size(h.captureTracks),1);
    assert.deepEqual(track.heard,["ended","mute","unmute"],"a track is followed once");
    context.state="closed"; track.readyState="ended";
    retained.push(context,track);
  }
  h.pruneTracked(h.audioContexts,h.closedContext);
  h.pruneTracked(h.captureTracks,h.endedTrack);
  assert.equal(h.audioContexts.length,0); assert.equal(h.captureTracks.length,0);
  assert.equal(h.uncertain,false,"completed calls do not exhaust the live-object budget");
  const running = new h.AudioContext(); let visited=0;
  h.pruneTracked(h.audioContexts,h.closedContext,()=>visited++);
  assert.equal(visited,1); assert.equal(h.audioContexts[0].deref(),running);
  for (let i=0;i<4097;i++) { const track={readyState:"live"}; retained.push(track); h.observeStream({tracks:[track]}); }
  assert.equal(h.captureTracks.length,4096); assert.equal(h.uncertain,true,"too many live captures still refuse discard");
  assert.equal(h.lostTrack,false,"no followed track went missing");
  console.log(`discard audio/capture weak tracking passed (${nativeDeviceQueue ? "device counts" : "plain"})`);
}

{
  const node = declarations.find(node => node.id?.name === "settleQuiet");
  const period = declarations.find(node => node.declarations?.[0]?.id?.name === "SETTLE_QUIET_MILLIS");
  const code = [period, node].map(node => source.slice(node.start, node.end)).join("\n");
  function pending(readyState = "complete", longTasks = true) {
    let now = 0, id = 0;
    const timers = new Map(), observers = [], listeners = new Map();
    class Observer {
      static supportedEntryTypes = longTasks ? ["resource", "longtask"] : ["resource"];
      constructor(handler) { this.handler = handler; this.records = []; observers.push(this); }
      observe() {}
      takeRecords() { return this.records.splice(0); }
      disconnect() { this.closed = true; }
    }
    const h = {
      nativeMutationObserver: Observer, nativePerformanceObserver: Observer, nativePromise: Promise,
      document: {readyState}, read: (_, document) => document.readyState, documentReadyStateGetter: {},
      apply: Reflect.apply, clockNow: () => now, actionFault: code => `E2:${code}`,
      fixedTimeout: (callback, delay) => { timers.set(++id, {at: now + delay, callback}); return id; },
      fixedClearTimeout: id => timers.delete(id),
      eventTargetAddEventListener: (key, fn) => listeners.set(key, fn),
      eventTargetRemoveEventListener: key => listeners.delete(key),
    };
    runInNewContext(code, h);
    const promise = h.settleQuiet("success", 500);
    function advance(to, blocked = false) {
      if (blocked) now = to;
      for (;;) {
        const next = [...timers].sort((a, b) => a[1].at - b[1].at)[0];
        if (!next || next[1].at > to) break;
        timers.delete(next[0]); now = Math.max(now, next[1].at); next[1].callback();
      }
      now = to;
    }
    return { observers, advance, promise, timers, listeners };
  }
  for (const index of [0, 1]) {
    const clock = pending();
    clock.advance(149);
    clock.observers[index].records.push({});
    clock.advance(150);
    clock.advance(299);
    assert.ok(clock.timers.size > 0);
    clock.advance(300);
    assert.equal(await clock.promise, "success");
    assert.ok(clock.observers.every(o => o.closed));
    assert.equal(clock.timers.size + clock.listeners.size, 0);
  }
  const cap = pending("loading");
  cap.advance(499); assert.ok(cap.timers.size > 0);
  cap.advance(500); assert.equal(await cap.promise, "E2:applied_unverified_postcondition");
  assert.equal(cap.timers.size + cap.listeners.size, 0);
  const late = pending();
  late.advance(510, true);
  assert.equal(await late.promise, "E2:applied_unverified_postcondition");
  const stalled = pending("complete", false);
  stalled.advance(75); stalled.advance(181, true); stalled.advance(330);
  assert.ok(stalled.timers.size > 0);
  stalled.advance(331); assert.equal(await stalled.promise, "success");
  assert.equal(stalled.timers.size + stalled.listeners.size, 0);
  console.log("Settle fake clock passed: 150 ms quiet, queued records, long-task stall, hard cap and cleanup.");
}
