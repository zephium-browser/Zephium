use std::collections::HashMap;

use zephium_core::ids::ScriptId;
use zephium_core::injection::MatchSet;
use zephium_core::ports::engine::{
    ContentScope, EngineEvent, Partition, RunAt, ScriptOwner, Shortcut, UserContent,
    UserContentApplyFailure, UserContentGeneration, UserContentSettlement, UserScript,
    UserScriptRefusal, UserScriptRefusalReason, UserStyle, World,
};

use super::EngineHost;

// Installed before every page script. It records otherwise non-enumerable
// unload/audio/capture state, while the query itself directly compares form
// controls with their defaults. This is a data-loss guard, not a capability:
// it exposes no Rust/native object and returns only a fixed boolean schema.
// Any hook replacement, excessive state, or exception becomes `uncertain`,
// which vetoes discard. A discarded page reloads when shown again, so only
// state a reload would lose is protected; ordinary scripted work (network,
// workers, canvas, history API) is not, and is deliberately left unpatched.
pub(super) const DISCARD_SAFETY_BOOTSTRAP_JS: &str = concat!(
    r#"(function(nativeDeviceQueue){
  'use strict';
  var key = '__zephium_discard_safety_v1__';
  if (Object.prototype.hasOwnProperty.call(globalThis, key)) return;
  var uncertain = false;
  // Inspection that may have missed form or editor state. It matters only once
  // the user has entered input here: without input there is nothing a reload
  // could lose that the page did not produce itself.
  var incomplete = false;
  var now = Performance.prototype.now;
  var lastActivity = Reflect.apply(now, performance, []);
  var lastEdit = -Infinity;
  var editedEver = false;
  var EDIT_GRACE_MS = 300000;
  var MAX_EDITED_ROOTS = 16;
  var editedRoots = [];
  var MAX_FOCUSED_FRAMES = 16;
  var focusedFrames = [];
  var MAX_DRAWN_CANVASES = 16;
  var drawnCanvases = [];
  var beforeUnload = [];
  var audioContexts = [];
  var captureTracks = [];
  var MAX_TRACKED = 4096;
  // Ordinary article and app pages exceed a few thousand elements. One bounded
  // walk per probe of a hidden page costs milliseconds.
  var MAX_SNAPSHOT_ELEMENTS = 50000;
  var MAX_SHADOW_ROOTS = 256;
  var shadowRoots = [];
  var shadowRootSet = new WeakSet();
  var apply = Reflect.apply;
  var construct = Reflect.construct;
  var weakSetAdd = WeakSet.prototype.add;
  var weakSetHas = WeakSet.prototype.has;
  var arrayPush = Array.prototype.push;
  // A hook is the native function behind a proxy: its name, length and
  // source text stay native, so pages and anti-bot checks that inspect
  // built-ins see nothing changed.
  function disguise(original, call) {
    return new Proxy(original, {
      apply: function(target, self, args) { return call(self, args); }
    });
  }

  function captureGetter(proto, name) {
    try {
      var descriptor = Object.getOwnPropertyDescriptor(proto, name);
      return descriptor && typeof descriptor.get === 'function' ? descriptor.get : null;
    } catch (_) { uncertain = true; return null; }
  }
  function callGetter(getter, value) {
    if (!getter) throw new Error('missing platform getter');
    return apply(getter, value, []);
  }

  var createTreeWalker = Document.prototype.createTreeWalker;
  var walkerNext = TreeWalker.prototype.nextNode;
  var elementMatches = Element.prototype.matches;
  var WeakReference = globalThis.WeakRef;
  var weakDeref = WeakReference && WeakReference.prototype.deref;
  var readyState = captureGetter(Document.prototype, 'readyState');
  var scrollingElement = captureGetter(Document.prototype, 'scrollingElement');
  var scrollLeft = captureGetter(Element.prototype, 'scrollLeft');
  var scrollTop = captureGetter(Element.prototype, 'scrollTop');
  var historyLength = captureGetter(History.prototype, 'length');
  var isContentEditable = captureGetter(HTMLElement.prototype, 'isContentEditable');
  var isConnected = captureGetter(Node.prototype, 'isConnected');
  var textContent = captureGetter(Node.prototype, 'textContent');
  var shadowRootGetter = captureGetter(Element.prototype, 'shadowRoot');
  var inputType = captureGetter(HTMLInputElement.prototype, 'type');
  var inputValue = captureGetter(HTMLInputElement.prototype, 'value');
  var inputDefaultValue = captureGetter(HTMLInputElement.prototype, 'defaultValue');
  var inputChecked = captureGetter(HTMLInputElement.prototype, 'checked');
  var inputDefaultChecked = captureGetter(HTMLInputElement.prototype, 'defaultChecked');
  var inputFiles = captureGetter(HTMLInputElement.prototype, 'files');
  var textareaValue = captureGetter(HTMLTextAreaElement.prototype, 'value');
  var textareaDefaultValue = captureGetter(HTMLTextAreaElement.prototype, 'defaultValue');
  var selectOptions = captureGetter(HTMLSelectElement.prototype, 'options');
  var optionSelected = captureGetter(HTMLOptionElement.prototype, 'selected');
  var optionDefaultSelected = captureGetter(HTMLOptionElement.prototype, 'defaultSelected');
  var mediaPaused = captureGetter(HTMLMediaElement.prototype, 'paused');
  var mediaEnded = captureGetter(HTMLMediaElement.prototype, 'ended');
  var mediaReadyState = captureGetter(HTMLMediaElement.prototype, 'readyState');
  var mediaMuted = captureGetter(HTMLMediaElement.prototype, 'muted');
  var mediaVolume = captureGetter(HTMLMediaElement.prototype, 'volume');
  var mediaSrcObject = captureGetter(HTMLMediaElement.prototype, 'srcObject');
  var pictureInPicture = captureGetter(Document.prototype, 'pictureInPictureElement');
  var videoPresentation = globalThis.HTMLVideoElement && captureGetter(HTMLVideoElement.prototype, 'webkitPresentationMode');
  var trackReadyState = globalThis.MediaStreamTrack &&
      captureGetter(MediaStreamTrack.prototype, 'readyState');
  var getTracks = globalThis.MediaStream && MediaStream.prototype.getTracks;
  var contextState = globalThis.BaseAudioContext &&
      captureGetter(BaseAudioContext.prototype, 'state');

  var elementProto = globalThis.Element && Element.prototype;
  var originalAttachShadow = elementProto && elementProto.attachShadow;
  var wrappedAttachShadow = originalAttachShadow;
  function rememberShadowRoot(root) {
    if (!root || apply(weakSetHas, shadowRootSet, [root])) return;
    if (!WeakReference || !weakDeref) { uncertain = true; return; }
    if (shadowRoots.length >= MAX_SHADOW_ROOTS) {
      // The observer must not keep detached component trees alive. Compact
      // only when admission needs space; no polling or finalizer is required.
      var retained = 0;
      for (var i = 0; i < shadowRoots.length; i++) {
        if (apply(weakDeref, shadowRoots[i], [])) shadowRoots[retained++] = shadowRoots[i];
      }
      shadowRoots.length = retained;
    }
    if (shadowRoots.length >= MAX_SHADOW_ROOTS) {
      incomplete = true;
      return;
    }
    apply(weakSetAdd, shadowRootSet, [root]);
    apply(arrayPush, shadowRoots, [new WeakReference(root)]);
  }
  try {
    if (typeof originalAttachShadow !== 'function' || !createTreeWalker || !walkerNext || !elementMatches || !weakDeref || !shadowRootGetter) {
      uncertain = true;
    } else {
      wrappedAttachShadow = disguise(originalAttachShadow, function(self, args) {
        var root = apply(originalAttachShadow, self, args);
        rememberShadowRoot(root);
        return root;
      });
      elementProto.attachShadow = wrappedAttachShadow;
    }
  } catch (_) { uncertain = true; }

  var eventTarget = globalThis.EventTarget && EventTarget.prototype;
  var originalAdd = eventTarget && eventTarget.addEventListener;
  var originalRemove = eventTarget && eventTarget.removeEventListener;
  var wrappedAdd = originalAdd;
  var wrappedRemove = originalRemove;
  function activity() { lastActivity = apply(now, performance, []); }
  for (var event of ['input','change','keydown','pointerdown','scroll','visibilitychange']) {
    apply(originalAdd, document, [event, activity, {capture:true,passive:true}]);
  }
  // Events and document.activeElement are retargeted to the outermost shadow
  // host. Follow focus through open roots and the tracked (also closed) ones
  // to the element the user is actually in.
  function hostedRoot(element) {
    var open = callGetter(shadowRootGetter, element);
    if (open) return open;
    for (var i = 0; i < shadowRoots.length; i++) {
      var root = apply(weakDeref, shadowRoots[i], []);
      if (root && root.host === element) return root;
    }
    return null;
  }
  function innermost(element) {
    for (var depth = 0; element && depth < 32; depth++) {
      var root = hostedRoot(element);
      var next = root && root.activeElement;
      if (!next || next === element) break;
      element = next;
    }
    return element;
  }
  function origin(event) {
    var path = event.composedPath ? event.composedPath() : [];
    var first = path.length ? path[0] : event.target;
    return first instanceof Element && hostedRoot(first) ? innermost(first) : first;
  }
  function remember(list, max, element) {
    for (var i = 0; i < list.length; i++) {
      if (apply(weakDeref, list[i], []) === element) return;
    }
    if (list.length >= max) { uncertain = true; return; }
    apply(arrayPush, list, [new WeakReference(element)]);
  }
  function attached(list) {
    for (var i = 0; i < list.length; i++) {
      var element = apply(weakDeref, list[i], []);
      if (element && callGetter(isConnected, element)) return true;
    }
    return false;
  }
  // Rich editors have no default value to compare with. Remember the edited
  // editing host and protect it while it still holds text: a sent chat box
  // empties itself, a closed composer disconnects, an unsent draft stays.
  function edited(event) {
    if (!event.isTrusted) return;
    lastEdit = apply(now, performance, []);
    editedEver = true;
    try {
      var host = origin(event);
      if (!(host instanceof HTMLElement) || !callGetter(isContentEditable, host)) return;
      while (host.parentElement && callGetter(isContentEditable, host.parentElement)) {
        host = host.parentElement;
      }
      for (var i = 0; i < editedRoots.length; i++) {
        if (apply(weakDeref, editedRoots[i], []) === host) return;
      }
      if (editedRoots.length >= MAX_EDITED_ROOTS) editedRoots.shift();
      apply(arrayPush, editedRoots, [new WeakReference(host)]);
    } catch (_) { uncertain = true; }
  }
  for (var event of ['input','change','drop','paste']) {
    apply(originalAdd, document, [event, edited, {capture:true,passive:true}]);
  }
  // Drawing, signatures and game state never fire input events. A canvas
  // the user pressed on protects its page while it stays attached; most
  // canvas editors autosave, but nothing here can prove that one did.
  apply(originalAdd, document, ['pointerdown', function(event) {
    if (!event.isTrusted) return;
    try {
      var target = origin(event);
      if (target instanceof HTMLCanvasElement) {
        lastEdit = apply(now, performance, []);
        editedEver = true;
        remember(drawnCanvases, MAX_DRAWN_CANVASES, target);
      }
    } catch (_) { uncertain = true; }
  }, {capture:true,passive:true}]);
  // This script runs only in the main frame. Input inside a child frame is
  // invisible here, but focus entering it blurs this window with the frame
  // as the active element. Any such frame protects the page while attached.
  apply(originalAdd, globalThis, ['blur', function(event) {
    if (!event.isTrusted || event.target !== globalThis) return;
    try {
      var frame = innermost(document.activeElement);
      if (!(frame instanceof HTMLIFrameElement || frame instanceof HTMLFrameElement)) return;
      remember(focusedFrames, MAX_FOCUSED_FRAMES, frame);
    } catch (_) { uncertain = true; }
  }, {capture:true,passive:true}]);
  function captureOption(options) {
    return options === true || (!!options && typeof options === 'object' && options.capture === true);
  }
  try {
    wrappedAdd = disguise(originalAdd, function(self, args) {
      var type = args[0], listener = args[1], options = args[2];
      if ((self === undefined || self === globalThis) && String(type).toLowerCase() === 'beforeunload' && listener != null) {
        var capture = captureOption(options);
        var found = false;
        for (var i = 0; i < beforeUnload.length; i++) {
          if (beforeUnload[i][0] === listener && beforeUnload[i][1] === capture) { found = true; break; }
        }
        if (!found) {
          if (beforeUnload.length < MAX_TRACKED) beforeUnload.push([listener, capture]);
          else incomplete = true;
        }
      }
      return apply(originalAdd, self, args);
    });
    wrappedRemove = disguise(originalRemove, function(self, args) {
      var type = args[0], listener = args[1], options = args[2];
      var result = apply(originalRemove, self, args);
      if ((self === undefined || self === globalThis) && String(type).toLowerCase() === 'beforeunload' && listener != null) {
        var capture = captureOption(options);
        for (var i = 0; i < beforeUnload.length; i++) {
          if (beforeUnload[i][0] === listener && beforeUnload[i][1] === capture) {
            beforeUnload.splice(i, 1); break;
          }
        }
      }
      return result;
    });
    eventTarget.addEventListener = wrappedAdd;
    eventTarget.removeEventListener = wrappedRemove;
  } catch (_) { uncertain = true; }

  // Tracking never owns an application's contexts/tracks. Prune closed,
  // ended and collected entries before checking the active-object ceiling.
  function pruneTracked(list, terminal, visit) {
    var retained = 0;
    for (var i = 0; i < list.length; i++) {
      var value = apply(weakDeref, list[i], []);
      if (!value && list === captureTracks && nativeDeviceQueue) lostTrack = true;
      if (!value || terminal(value)) continue;
      list[retained++] = list[i];
      if (visit) visit(value);
    }
    list.length = retained;
  }
  function rememberTracked(list, value, terminal) {
    if (!WeakReference || !weakDeref) { uncertain = true; return; }
    pruneTracked(list, terminal);
    if (terminal(value)) return;
    for (var i = 0; i < list.length; i++) {
      if (apply(weakDeref, list[i], []) === value) return;
    }
    if (list.length >= MAX_TRACKED) { uncertain = true; return; }
    apply(arrayPush, list, [new WeakReference(value)]);
  }
  function endedTrack(track) {
    if (!nativeDeviceQueue) return !liveTrack(track);
    if (callGetter(trackReadyState, track) !== 'ended') return false;
    // Keep only counts after pruning. The native getter is terminal and
    // deleting the original makes repeated observations count exactly once.
    if (apply(removeOriginal, deviceTracks, [track])) {
      var kind = callGetter(trackKind, track);
      if (kind === 'video') endedCameras++;
      else if (kind === 'audio') endedMicrophones++;
      else lostTrack = true;
    }
    return true;
  }
  function closedContext(context) { return callGetter(contextState, context) === 'closed'; }
  // Track observations are hints, never a permission or proof of a stop.
  // The host waits on one promise. No page can call a native message handler.
  var openForCapture = false, frameScreen = false;
  var usedCamera = false, usedMicrophone = false, waitingForFocus = [], captureSession = {};
  var stopMessage = Event.prototype.stopImmediatePropagation;
  function inFront() {
    return openForCapture && callGetter(visible, document) === 'visible' && apply(hasFocus, document, []);
  }
  function wakeMedia() {
    if (!waitingForFocus.length || !inFront()) return;
    var waiting = waitingForFocus;
    waitingForFocus = [];
    for (var i = 0; i < waiting.length; i++) waiting[i]();
  }
  function canRepeat(constraints) {
    return constraints && (constraints.audio || constraints.video) &&
      (!constraints.audio || usedMicrophone) && (!constraints.video || usedCamera);
  }
  var sources = new WeakMap(), mutedHere = new WeakSet(), notifyTracks, wakeTracks, nextReport;
  // Only original device tracks can account for native grants. Clones still
  // have to end, but can never stand in for a missing original.
  var deviceTracks = nativeDeviceQueue && new WeakSet(), lostTrack = false;
  var addOriginal = WeakSet.prototype.add, isOriginal = WeakSet.prototype.has;
  var removeOriginal = WeakSet.prototype.delete, endedCameras = 0, endedMicrophones = 0;
  var retired;
  function intactTracks() {
    return !lostTrack && !uncertain && !frameScreen &&
      trackProto.clone === wrappedClone && streamProto.clone === wrappedStreamClone &&
      mediaHooks[0] && mediaHooks[0][0].getUserMedia === mediaHooks[0][2];
  }
  function recordRetired() {
    pruneTracked(captureTracks, endedTrack);
    if (!captureTracks.length && intactTracks()) {
      retired = 'retired:' + endedCameras + ':' + endedMicrophones;
    }
  }
  if (nativeDeviceQueue) {
    // Keep later prototype edits from hiding a clone or substituting a stream.
    sources = {has:sources.has.bind(sources), get:sources.get.bind(sources), set:sources.set.bind(sources)};
    var mediaThen = Promise.prototype.then;
    var inputs = new WeakSet(), interrupted = 0, owns = Object.hasOwn;
    var settings = globalThis.MediaStreamTrack && MediaStreamTrack.prototype.getSettings;
  }
  var TrackPromise = Promise, resolveTrack = Promise.resolve.bind(Promise);
  var later = globalThis.setTimeout.bind(globalThis);
  var hasFocus = Document.prototype.hasFocus;
  var visible = captureGetter(Document.prototype, 'visibilityState');
  function trackState() {
    var values = {camera:0, microphone:0, screen:0};
    pruneTracked(captureTracks, endedTrack, function(track) {
      var key = sources.get(track);
      if (key && values[key] !== 1) values[key] = track.enabled && !track.muted ? 1 : 2;
    });
    // A terminal reason belongs to the absent device, never to Stop proof.
    return '' + (values.camera || (interrupted & 1 ? 4 : 0)) +
      (values.microphone || (interrupted & 2 ? 4 : 0)) + (frameScreen ? 3 : values.screen);
  }
  function changedTrack() {
    if (!notifyTracks || wakeTracks) return;
    wakeTracks = later(function() {
      wakeTracks = null;
      if (notifyTracks) notifyTracks();
    }, 80);
  }
  function trackEnded(event) {
    // The page can drop its last reference before the delayed watch runs.
    // Read the native state while the track is still reachable.
    if (nativeDeviceQueue) {
      var source = sources.get(this), last = true;
      pruneTracked(captureTracks, endedTrack, function(other) {
        if (sources.get(other) === source) last = false;
      });
      if (last && event && event.isTrusted && apply(removeOriginal, inputs, [this]) &&
          callGetter(trackReadyState, this) === 'ended') {
        interrupted |= source === 'camera' ? 1 : 2;
      }
    }
    changedTrack();
  }
  function rememberTrack(track, source) {
    if (!source || sources.has(track)) return;
    rememberTracked(captureTracks, track, endedTrack);
    sources.set(track, source);
    if (nativeDeviceQueue && source !== 'screen') {
      interrupted &= source === 'camera' ? ~1 : ~2;
      // Only a native input track, never a page-created stream or display.
      var info;
      try { info = settings && apply(settings, track, []); } catch (_) {}
      if (info && owns(info, 'deviceId') && info.deviceId && !owns(info, 'displaySurface') &&
          callGetter(trackKind, track) === (source === 'camera' ? 'video' : 'audio')) {
        apply(addOriginal, inputs, [track]);
      }
    }
    apply(originalAdd, track, ['ended', trackEnded]);
    for (var event of ['mute', 'unmute']) apply(originalAdd, track, [event, changedTrack]);
    changedTrack();
  }
  if (globalThis.MediaStreamTrack && globalThis.MediaDevices) {
    try {
      apply(originalAdd, globalThis, ['focus', wakeMedia]);
      apply(originalAdd, document, ['visibilitychange', wakeMedia]);
      apply(originalAdd, globalThis, ['pagehide', function() { waitingForFocus = []; openForCapture = false; }]);
      // A subframe can only add uncertainty. It cannot grant access, send
      // native messages, identify a site or clear another frame's sign.
      apply(originalAdd, globalThis, ['message', function(event) {
        if (event.isTrusted && event.source && event.source !== globalThis &&
            event.data === '__zephium_display_frame_v1__') {
          apply(stopMessage, event, []);
          if (frameScreen) return;
          frameScreen = true;
          changedTrack();
        }
      }, true]);
      var trackProto = MediaStreamTrack.prototype;
      var trackKind = nativeDeviceQueue && captureGetter(trackProto, 'kind');
      var enabled = Object.getOwnPropertyDescriptor(trackProto, 'enabled');
      var setEnabled = enabled.set;
      var stopTrack = trackProto.stop;
      var cloneTrack = trackProto.clone;
      enabled.set = disguise(setEnabled, function(track, args) {
        var result = apply(setEnabled, track, args);
        mutedHere.delete(track);
        if (sources.has(track)) changedTrack();
        return result;
      });
      Object.defineProperty(trackProto, 'enabled', enabled);
      trackProto.stop = disguise(stopTrack, function(track, args) {
        var result = apply(stopTrack, track, args);
        if (sources.has(track)) trackEnded();
        return result;
      });
      var wrappedClone = trackProto.clone = disguise(cloneTrack, function(track, args) {
        var copy = apply(cloneTrack, track, args);
        try { rememberTrack(copy, sources.get(track)); } catch (_) { uncertain = true; }
        return copy;
      });
      var cloneStream = MediaStream.prototype.clone;
      var streamProto = MediaStream.prototype, wrappedStreamClone;
      if (cloneStream) wrappedStreamClone = streamProto.clone = disguise(cloneStream, function(stream, args) {
        var copy = apply(cloneStream, stream, args);
        try {
          var originals = apply(getTracks, stream, []), copies = apply(getTracks, copy, []);
          for (var i = 0; i < originals.length; i++) rememberTrack(copies[i], sources.get(originals[i]));
        } catch (_) { uncertain = true; }
        return copy;
      });
      Object.defineProperty(globalThis, '__zephium_tracks_v1__', {value:function(action, key) {
        if (action === 'open' || action === 'hide') { openForCapture = action === 'open'; wakeMedia(); return; }
        if (nativeDeviceQueue && action === 'retired') {
          recordRetired();
          return intactTracks() ? retired : undefined;
        }
        if (action === 'watch') {
          var observed = trackState();
          if (observed !== key) return resolveTrack(observed);
          if (!nextReport) nextReport = new TrackPromise(function(resolve) {
            notifyTracks = function() {
              var state = trackState();
              if (state !== observed) { nextReport = notifyTracks = null; resolve(state); }
            };
          });
          return nextReport;
        }
        if (action === 'stop') {
          interrupted = 0;
          captureSession = {};
          usedCamera = usedMicrophone = false;
          var cancelled = waitingForFocus;
          waitingForFocus = [];
          for (var i = 0; i < cancelled.length; i++) cancelled[i]();
        }
        var verify = nativeDeviceQueue && action === 'stop' && key === 'all';
        var stopped = 0, ended = true;
        pruneTracked(captureTracks, endedTrack, function(track) {
          if (key !== 'all' && sources.get(track) !== key) return;
          if (action === 'stop') apply(stopTrack, track, []);
          if (verify) {
            if (callGetter(trackReadyState, track) !== 'ended') ended = false;
            if (apply(isOriginal, deviceTracks, [track])) {
              var kind = callGetter(trackKind, track);
              if (kind === 'video') stopped |= 1;
              else if (kind === 'audio') stopped |= 2;
              else ended = false;
            }
          }
          if (action === 'mute' && track.enabled) {
            apply(setEnabled, track, [false]); mutedHere.add(track);
          }
          if (action === 'resume' && mutedHere.delete(track)) apply(setEnabled, track, [true]);
        });
        // Release the old watch before a renewed track can restore the same
        // digits. Background timers may otherwise skip the intervening zero.
        if (verify && notifyTracks) notifyTracks();
        else changedTrack();
        if (verify && ended && stopped) {
          pruneTracked(captureTracks, endedTrack);
          if (!captureTracks.length && intactTracks()) {
            return 'ended:' + endedCameras + ':' + endedMicrophones + ':' + stopped;
          }
        }
      }});
    } catch (_) { uncertain = true; }
  }
  function observeStream(stream, display, originals) {
    try {
      var previous = interrupted;
      // The next Allow and its stream can beat the host's read-back. Record
      // the last empty boundary before registering any part of the stream.
      if (originals && !display) recordRetired();
      var tracks = apply(getTracks, stream, []);
      for (var i = 0; i < tracks.length; i++) {
        var kind = nativeDeviceQueue ? callGetter(trackKind, tracks[i]) : tracks[i].kind;
        if (!display) {
          if (originals) apply(addOriginal, originals, [tracks[i]]);
          if (kind === 'video') usedCamera = true;
          if (kind === 'audio') usedMicrophone = true;
        }
        rememberTrack(tracks[i], display ? 'screen' : kind === 'video' ? 'camera' : 'microphone');
      }
      // Do not wait for a background timer to retract a pending end.
      if (previous !== interrupted && notifyTracks) notifyTracks();
    } catch (_) { uncertain = true; }
    return stream;
  }
  function wrapMediaMethod(proto, name) {
    try {
      if (!proto || typeof proto[name] !== 'function') return;
      var original = proto[name];
      var wrapped = disguise(original, function(self, args) {
        var display = name === 'getDisplayMedia';
        var session = captureSession;
        function aborted() { return new DOMException('Capture stopped', 'AbortError'); }
        function start() {
          if (session !== captureSession) throw aborted();
          var pending = apply(original, self, args);
          function received(stream) {
            if (session === captureSession) return observeStream(stream, display, deviceTracks);
            // A picker or a native grant can finish after Stop.
            var tracks = apply(getTracks, stream, []);
            for (var i = 0; i < tracks.length; i++) apply(stopTrack, tracks[i], []);
            throw aborted();
          }
          return nativeDeviceQueue ? apply(mediaThen, pending, [received]) : resolveTrack(pending).then(received);
        }
        // Only the top document receives open/hide. A frame need never have
        // keyboard focus. On Windows the native queue owns the entry gate.
        if (!display && nativeDeviceQueue) return start();
        if (inFront() || (!display && canRepeat(args[0]))) return start();
        if (display) return TrackPromise.reject(new DOMException('Page is not in front', 'NotAllowedError'));
        if (waitingForFocus.length >= 8) return TrackPromise.reject(new DOMException('Too many requests', 'AbortError'));
        return new TrackPromise(function(resolve) { apply(arrayPush, waitingForFocus, [resolve]); }).then(start);
      });
      proto[name] = wrapped;
      return [proto, name, wrapped];
    } catch (_) { uncertain = true; return null; }
  }
  var mediaHooks = [];
  if (globalThis.MediaDevices) {
    mediaHooks.push(wrapMediaMethod(MediaDevices.prototype, 'getUserMedia'));
    mediaHooks.push(wrapMediaMethod(MediaDevices.prototype, 'getDisplayMedia'));
  }

  var audioHooks = [];
  function wrapAudioConstructor(name) {
    try {
      var original = globalThis[name];
      if (typeof original !== 'function') return;
      var wrapped = new Proxy(original, {
        construct: function(target, args, newTarget) {
          var value = construct(target, args, newTarget === wrapped ? target : newTarget);
          rememberTracked(audioContexts, value, closedContext);
          return value;
        }
      });
      globalThis[name] = wrapped;
      audioHooks.push([name, wrapped]);
    } catch (_) { uncertain = true; }
  }
  wrapAudioConstructor('AudioContext');
  if (globalThis.webkitAudioContext !== globalThis.AudioContext) {
    wrapAudioConstructor('webkitAudioContext');
  }

  function liveTrack(track) {
    return callGetter(trackReadyState, track) === 'live';
  }
  function report() {
    var dirtyForm = false;
    var editable = false;
    var media = false;
    var mutedOnly = false;
    var audioContext = false;
    var capture = false;
    var frameInput = false;
    var localUncertain = uncertain;
    var localIncomplete = incomplete;
    try {
      // Monitoring libraries commonly wrap these again; only beforeunload
      // tracking depends on them, and beforeunload is gated on input.
      if (eventTarget.addEventListener !== wrappedAdd || eventTarget.removeEventListener !== wrappedRemove) {
        localIncomplete = true;
      }
      for (var h = 0; h < mediaHooks.length; h++) {
        var hook = mediaHooks[h];
        if (hook && hook[0][hook[1]] !== hook[2]) localUncertain = true;
      }
      for (var a = 0; a < audioHooks.length; a++) {
        if (globalThis[audioHooks[a][0]] !== audioHooks[a][1]) localUncertain = true;
      }
      if (!elementProto || elementProto.attachShadow !== wrappedAttachShadow) {
        localIncomplete = true;
      }

      // One bounded snapshot replaces full-document querySelectorAll arrays
      // and repeated shadow-tree scans. The former '*' query allocated every
      // element before enforcing a cap. A partial scan never proves a form
      // clean, so it protects any document the user has entered input into.
      if (!createTreeWalker || !walkerNext || !elementMatches || !weakDeref) return 256;
      var snapshotElements = [];
      function append(scope) {
        var walker = apply(createTreeWalker, document, [scope, 1]);
        var node;
        while ((node = apply(walkerNext, walker, []))) {
          if (snapshotElements.length >= MAX_SNAPSHOT_ELEMENTS) return false;
          apply(arrayPush, snapshotElements, [node]);
          // Parser-created open roots bypass attachShadow and imply closed
          // ones may exist too. Inspect the open ones and mark the scan partial.
          var untracked = callGetter(shadowRootGetter, node);
          if (untracked && !apply(weakSetHas, shadowRootSet, [untracked])) {
            localIncomplete = true;
            rememberShadowRoot(untracked);
          }
        }
        return true;
      }
      var complete = append(document);
      for (var r = 0; complete && r < shadowRoots.length; r++) {
        var root = apply(weakDeref, shadowRoots[r], []);
        if (root) complete = append(root);
      }
      // Includes a live root beyond the tracking cap discovered just now.
      localIncomplete = localIncomplete || !complete || incomplete;
      localUncertain = localUncertain || uncertain;
      function collect(selector) {
        var values = [];
        for (var n = 0; n < snapshotElements.length; n++) {
          if (apply(elementMatches, snapshotElements[n], [selector])) apply(arrayPush, values, [snapshotElements[n]]);
        }
        return values;
      }
      if (collect('template[shadowrootmode],template[shadowroot]').length !== 0) {
        localIncomplete = true;
      }

      var controls = collect('input,textarea,select');
      if (controls.length > MAX_TRACKED) localIncomplete = true;
      for (var i = 0; i < controls.length && i < MAX_TRACKED && !dirtyForm; i++) {
        var control = controls[i];
        if (control instanceof HTMLInputElement) {
          var type = String(callGetter(inputType, control)).toLowerCase();
          if (type === 'checkbox' || type === 'radio') {
            dirtyForm = callGetter(inputChecked, control) !== callGetter(inputDefaultChecked, control);
          } else if (type === 'file') {
            var files = callGetter(inputFiles, control);
            dirtyForm = !!files && files.length !== 0;
          } else if (type !== 'button' && type !== 'submit' && type !== 'reset' &&
                     type !== 'image' && type !== 'hidden') {
            dirtyForm = callGetter(inputValue, control) !== callGetter(inputDefaultValue, control);
          }
        } else if (control instanceof HTMLTextAreaElement) {
          dirtyForm = callGetter(textareaValue, control) !== callGetter(textareaDefaultValue, control);
        } else if (control instanceof HTMLSelectElement) {
          var options = callGetter(selectOptions, control);
          if (options.length > MAX_TRACKED) localIncomplete = true;
          for (var o = 0; o < options.length && o < MAX_TRACKED; o++) {
            if (callGetter(optionSelected, options[o]) !== callGetter(optionDefaultSelected, options[o])) {
              dirtyForm = true; break;
            }
          }
        }
      }

      editable = document.designMode === 'on';
      for (var e = 0; e < editedRoots.length && !editable; e++) {
        var root = apply(weakDeref, editedRoots[e], []);
        editable = !!root && callGetter(isConnected, root) &&
            String(callGetter(textContent, root)).trim() !== '';
      }
      var elements = collect('audio,video');
      if (elements.length > MAX_TRACKED) localIncomplete = true;
      var playing = false;
      if (pictureInPicture && callGetter(pictureInPicture, document)) media = true;
      for (var m = 0; m < elements.length && m < MAX_TRACKED; m++) {
        var element = elements[m];
        if (videoPresentation && apply(elementMatches, element, ['video']) &&
            callGetter(videoPresentation, element) === 'picture-in-picture') media = true;
        // Muted autoplay loses nothing on reload; audible playback does.
        if (!callGetter(mediaPaused, element) && !callGetter(mediaEnded, element) &&
            callGetter(mediaReadyState, element) > 0) {
          playing = true;
          if (!callGetter(mediaMuted, element) && callGetter(mediaVolume, element) > 0) media = true;
        }
        var stream = callGetter(mediaSrcObject, element);
        if (stream && getTracks) {
          var tracks = apply(getTracks, stream, []);
          for (var t = 0; t < tracks.length; t++) if (liveTrack(tracks[t])) capture = true;
        }
      }
      pruneTracked(audioContexts, closedContext, function(context) {
        if (callGetter(contextState, context) === 'running') audioContext = true;
      });
      pruneTracked(captureTracks, endedTrack, function() { capture = true; });
      // A visibility change can restart even a paused player.
      if (nativeDeviceQueue && arguments[0] === true &&
          (localIncomplete || elements.length || audioContexts.length ||
           collect('iframe,frame').length)) {
        localUncertain = true;
      }
      // Native playback state cannot tell muted from audible. A complete scan
      // of a frameless document whose playing media is all muted explains it.
      mutedOnly = playing && !media && complete && elements.length <= MAX_TRACKED &&
          collect('iframe,frame').length === 0;
      // Focus still inside a child frame needs no observed transition.
      var active = innermost(document.activeElement);
      frameInput = active instanceof HTMLIFrameElement || active instanceof HTMLFrameElement ||
          attached(focusedFrames);
      if (attached(drawnCanvases)) editable = true;
    } catch (_) { localUncertain = true; }

    // Fixed primitive bitmask: ready=bit0; every protection/uncertainty fact
    // occupies bits1..11; bit 1024 is informational (playback is muted, see
    // above) and never vetoes on its own. Native JSON conversion
    // can therefore produce at most four ASCII bytes and never traverses a
    // page-controlled toJSON. Media inside child frames is covered natively.
    var at = apply(now, performance, []);
    // Many sites register beforeunload unconditionally. It guards something
    // only once the user has entered input into this document.
    // A script-filled field or an editor the user never typed into reloads
    // to the same state, so user-data facts all require input first.
    return (callGetter(readyState, document) === 'complete' ? 1 : 0) |
      ((editedEver && (beforeUnload.length !== 0 || typeof globalThis.onbeforeunload === 'function')) ? 2 : 0) |
      ((editedEver && dirtyForm) ? 4 : 0) | ((editedEver && editable) ? 8 : 0) | (media ? 16 : 0) |
      (audioContext ? 32 : 0) | (capture ? 64 : 0) | (frameInput ? 128 : 0) |
      ((localUncertain || (editedEver && localIncomplete)) ? 256 : 0) |
      (at - lastActivity < 1000 ? 512 : 0) | (mutedOnly ? 1024 : 0) |
      (at - lastEdit < EDIT_GRACE_MS ? 2048 : 0);
  }
  try {
    Object.defineProperty(report, 'top', {value: function(allowBootstrap) {
      var mask = report();
      if ((mask & ~1024) !== 1) return mask;
      try {
        var scroller = callGetter(scrollingElement, document);
        if (!scroller || callGetter(scrollLeft, scroller) !== 0 || callGetter(scrollTop, scroller) !== 0) return 256;
        var length = callGetter(historyLength, history);
        return length === 1 || (allowBootstrap === true && length === 2) ? mask : 256;
      } catch (_) { return 256; }
    }, writable:false, configurable:false});
    Object.freeze(report);
    Object.defineProperty(globalThis, key, {
      value: report, writable: false, configurable: false, enumerable: false
    });
  } catch (_) { uncertain = true; }
})("#,
    cfg!(windows),
    ")"
);

#[cfg(any(not(target_os = "windows"), test))]
pub(super) const DISCARD_SAFETY_QUERY_JS: &str = r#"(function(){
  'use strict';
  try {
    var query = globalThis.__zephium_discard_safety_v1__;
    if (typeof query !== 'function') throw new Error('missing safety tracker');
    return query();
  } catch (_) {
    return 256;
  }
})()"#;

#[cfg(target_os = "windows")]
pub(super) const DISCARD_TOP_QUERY_JS: &str =
    "(()=>{try{return globalThis.__zephium_discard_safety_v1__.top(false)}catch(_){return 256}})()";
#[cfg(target_os = "windows")]
pub(super) const DISCARD_BOOTSTRAP_TOP_QUERY_JS: &str =
    "(()=>{try{return globalThis.__zephium_discard_safety_v1__.top(true)}catch(_){return 256}})()";

// Suspension keeps every byte of page state, so only audible or capturing
// work vetoes it; readiness, edits and uncertainty matter only to discard.
#[cfg(target_os = "windows")]
pub(super) const SUSPEND_ACTIVITY_QUERY_JS: &str = "(()=>{try{const mask=globalThis.__zephium_discard_safety_v1__();return typeof mask==='number'?((mask&(16|32|64))?mask:1):256}catch(_){return 256}})()";

// Only a complete, quiet document without media may take a recovery wake.
#[cfg(windows)]
pub(super) const SUSPEND_RECOVERY_QUERY_JS: &str = r#"(()=>{
  try {
    const mask = globalThis.__zephium_discard_safety_v1__(true);
    if (mask === 1) return true;
    return typeof mask === 'number' && !(mask & (16|32|64)) ? 1 : 256;
  } catch (_) { return 256; }
})()"#;

#[cfg(feature = "check-app")]
macro_rules! result_reader {
    () => {
        include_str!("results_outline.js")
    };
}
#[cfg(not(feature = "check-app"))]
macro_rules! result_reader {
    () => {
        "readResults = results;"
    };
}

// Capture native string/DOM intrinsics before page script can replace them.
// The locked function returns one primitive string: truncation flag + at most
// the requested number of UTF-16 units. This gives native JSON conversion a
// calculable bound and never traverses a page-controlled object/toJSON hook.
pub(super) const EXTRACT_HTML_BOOTSTRAP_JS: &str = concat!(
    r#"(function(){
  'use strict';
  var key = '__zephium_extract_html_v1__';
  if (Object.prototype.hasOwnProperty.call(globalThis, key)) return;
  try {
    var apply = Reflect.apply;
    var slice = String.prototype.slice;
    var descriptor = Object.getOwnPropertyDescriptor(Element.prototype, 'outerHTML');
    var getter = descriptor && descriptor.get;
    if (typeof apply !== 'function' || typeof slice !== 'function' || typeof getter !== 'function') return;
    var readResults;
    var host = location.hostname;
    if (host === 'www.google.com' || host === 'www.bing.com' || host === 'search.brave.com' ||
        host === 'duckduckgo.com' || host === 'html.duckduckgo.com') {
      try {
 "#,
    include_str!("results_snapshot.js"),
    include_str!("answers_snapshot.js"),
    include_str!("walls_snapshot.js"),
    result_reader!(),
    r#"
      } catch (_) {}
    }
    var extract = function(max, engine, tileLimit) {
      try {
        if (engine) return readResults ? readResults(engine, tileLimit) : null;
        var root = document.documentElement;
        var html = root ? apply(getter, root, []) : '';
        if (typeof html !== 'string') return null;
        return (html.length > max ? '1' : '0') + apply(slice, html, [0, max]);
      } catch (_) { return null; }
    };
    Object.defineProperty(globalThis, key, {
      value: extract, writable: false, configurable: false, enumerable: false
    });
  } catch (_) {}
})()"#
);

pub(super) const MAX_HTML_CHARS: usize = 2 * 1024 * 1024;
// JSON may encode each UTF-16 unit as six ASCII bytes (`\uXXXX`), plus the
// one-unit flag and surrounding quotes. The bootstrap enforces this before
// the platform creates the callback string.
pub(super) const MAX_HTML_RESULT_BYTES: usize = (MAX_HTML_CHARS + 1) * 6 + 2;
pub(super) const EXTRACT_HTML_JS: &str = "(function(){try{var f=globalThis.__zephium_extract_html_v1__;return typeof f==='function'?f(__MAX__):null}catch(_){return null}})()";

// WebView2 156 exposes conditional creation but kills the renderer when its
// browser-side Edge passkey-upgrade feature is disabled (#345). Chromium has
// removed the old feature switches. Refuse that optional operation during the
// native dictionary conversion, preserving ordinary WebAuthn and its validation.
#[cfg(any(target_os = "windows", test))]
const WINDOWS_PASSKEY_UPGRADE_GUARD_JS: &str = r#"(() => {
  const container = globalThis.CredentialsContainer?.prototype;
  const credential = globalThis.PublicKeyCredential;
  if (typeof container?.create !== 'function' || !credential) return;
  const apply = Reflect.apply;
  const get = Reflect.get;
  const toString = String;
  const Exception = DOMException;
  const then = Promise.prototype.then;
  const create = Object.getOwnPropertyDescriptor(container, 'create');
  Object.defineProperty(container, 'create', {...create, value: new Proxy(create.value, {
    apply(target, receiver, args) {
      const options = args[0];
      if (options !== null && (typeof options === 'object' || typeof options === 'function')) {
        args[0] = new Proxy({}, {
          get(_target, key) {
            const value = get(options, key, options);
            if (key !== 'mediation' || value === undefined || typeof value === 'symbol') return value;
            const mediation = toString(value);
            if (mediation === 'conditional') throw new Exception('', 'NotSupportedError');
            return mediation;
          }
        });
      }
      return apply(target, receiver, args);
    }
  })});
  const capabilities = Object.getOwnPropertyDescriptor(credential, 'getClientCapabilities');
  if (typeof capabilities?.value === 'function') {
    Object.defineProperty(credential, 'getClientCapabilities', {...capabilities,
      value: new Proxy(capabilities.value, {
        apply(target, receiver, args) {
          return apply(then, apply(target, receiver, args), [value => ({...value, conditionalCreate: false})]);
        }
      })
    });
  }
})();"#;

fn style_script(style: &UserStyle) -> UserScript {
    // WebView2 runs document-start scripts before <html> exists; WebKit does
    // not. The observer path injects the instant the root appears.
    let source = format!(
        "(function(){{var css={};function add(){{var s=document.createElement('style');s.textContent=css;(document.head||document.documentElement).appendChild(s)}}if(document.head||document.documentElement){{add()}}else{{new MutationObserver(function(_,o){{if(document.documentElement){{o.disconnect();add()}}}}).observe(document,{{childList:true}})}}}})()",
        // Serializing a valid Rust string as one JSON string has no semantic
        // failure mode. Treat an impossible formatter failure as an empty
        // literal rather than interpolating unquoted source.
        serde_json::to_string(style.css.as_ref()).unwrap_or_else(|_| "\"\"".to_string())
    );
    let world = match style.owner {
        ScriptOwner::Builtin => World::Page,
        ScriptOwner::Principal(principal) => World::Isolated(principal),
    };
    UserScript {
        id: style.id,
        owner: style.owner,
        source: source.into(),
        world,
        matches: style.matches.clone(),
        run_at: RunAt::DocumentStart,
        all_frames: style.all_frames,
    }
}

fn builtin_script(id: u128, source: &str, all_frames: bool) -> UserScript {
    UserScript {
        id: ScriptId::from(id),
        owner: ScriptOwner::Builtin,
        source: source.into(),
        world: World::Page,
        matches: MatchSet::all_urls(),
        run_at: RunAt::DocumentStart,
        all_frames,
    }
}

/// The blocker's document script, with the shared picker in its own scope.
const CONTENT_STYLE_JS: &str = concat!(
    "(() => {\n",
    include_str!("picker_kit.js"),
    "\n",
    include_str!("content_style.js"),
    "\n})();\n"
);

#[derive(Clone, Copy)]
struct ProtectedScriptSpec {
    id: u128,
    source: &'static str,
    all_frames: bool,
}

const PROTECTED_SCRIPT_SPECS: [ProtectedScriptSpec;
    4 + cfg!(not(target_os = "macos")) as usize + 3 * cfg!(target_os = "windows") as usize] = [
    // WebKit exposes no public display permission delegate. An all-frame
    // hook can report a successful picker but cannot verify the track lifetime.
    ProtectedScriptSpec {
        id: 9,
        source: r#"(function(){
          if (window === top || !globalThis.MediaDevices) return;
          const proto = MediaDevices.prototype, original = proto.getDisplayMedia;
          if (!original) return;
          const apply = Reflect.apply;
          proto.getDisplayMedia = new Proxy(original, {apply(fn, self, args) {
            return apply(fn, self, args).then(stream => {
              try { top.postMessage('__zephium_display_frame_v1__', '*'); } catch (_) {}
              return stream;
            });
          }});
        })();"#,
        all_frames: true,
    },
    ProtectedScriptSpec {
        id: 6,
        source: CONTENT_STYLE_JS,
        all_frames: false,
    },
    ProtectedScriptSpec {
        id: 1,
        source: DISCARD_SAFETY_BOOTSTRAP_JS,
        all_frames: false,
    },
    ProtectedScriptSpec {
        id: 2,
        source: EXTRACT_HTML_BOOTSTRAP_JS,
        all_frames: false,
    },
    // WKWebView has no page-initiated print surface, so only WebView2 needs
    // the guard; on macOS it would only mark built-ins as altered.
    #[cfg(not(target_os = "macos"))]
    ProtectedScriptSpec {
        id: 3,
        source: crate::PAGE_PRINT_DENY_SCRIPT,
        all_frames: true,
    },
    // macOS runs the store script in a world of its own, from the view.
    #[cfg(target_os = "windows")]
    ProtectedScriptSpec {
        // The desktop's global page style already owns builtin ID 4.
        id: 5,
        source: zephium_webext::store::PAGE_SCRIPT,
        all_frames: false,
    },
    #[cfg(target_os = "windows")]
    ProtectedScriptSpec {
        id: 7,
        source: WINDOWS_PASSKEY_UPGRADE_GUARD_JS,
        all_frames: true,
    },
    // Extension pages in tabs and frames, including the pop-outs they open.
    #[cfg(target_os = "windows")]
    ProtectedScriptSpec {
        id: 8,
        source: zephium_webext::windows::WINDOW_REMOVE_SCRIPT,
        all_frames: true,
    },
];

/// Exact native installation descriptors for the feature-gated macOS
/// WKWebExtension admission probe. Keeping the probe sourced from this single
/// registry makes a future protected-script addition fail the installed-state
/// gate unless its real source and frame scope survive native extension
/// load/unload as well.
#[cfg(all(target_os = "macos", feature = "agentic-browser-qa"))]
pub(crate) fn protected_script_specs_for_native_probe(
) -> [(&'static str, bool); PROTECTED_SCRIPT_SPECS.len()] {
    PROTECTED_SCRIPT_SPECS.map(|spec| (spec.source, spec.all_frames))
}

fn protected_scripts() -> &'static [UserScript; PROTECTED_SCRIPT_SPECS.len()] {
    // These descriptors contain only immutable, profile-independent source
    // and matching rules. Each view still gets its own native registrations
    // and document state; sharing Rust source buffers grants no shared world.
    static SCRIPTS: std::sync::OnceLock<[UserScript; PROTECTED_SCRIPT_SPECS.len()]> =
        std::sync::OnceLock::new();
    SCRIPTS.get_or_init(|| {
        PROTECTED_SCRIPT_SPECS.map(|spec| builtin_script(spec.id, spec.source, spec.all_frames))
    })
}

fn is_protected_builtin_id(id: ScriptId) -> bool {
    PROTECTED_SCRIPT_SPECS
        .iter()
        .any(|spec| id == ScriptId::from(spec.id))
}

struct ScopedUserContent {
    generation: UserContentGeneration,
    scripts: Vec<UserScript>,
    retained_budget_bytes: usize,
}

#[derive(Default)]
pub(super) struct UserContentRegistry {
    languages: HashMap<zephium_core::ids::ProfileId, UserScript>,
    scopes: HashMap<ContentScope, ScopedUserContent>,
    high_water: HashMap<ContentScope, UserContentGeneration>,
}

impl UserContentRegistry {
    fn generation(&self, scope: ContentScope) -> Option<UserContentGeneration> {
        self.scopes.get(&scope).map(|entry| entry.generation)
    }

    fn admit_generation(
        &mut self,
        scope: ContentScope,
        generation: UserContentGeneration,
    ) -> Result<(), UserContentApplyFailure> {
        if scope == ContentScope::Global {
            // Global injected content is a host bootstrap authority, not an
            // extension/userscript scope. Keeping it out of the runtime port
            // prevents one profile-mapping bug from crossing profile and
            // private-browsing boundaries.
            return Err(UserContentApplyFailure::ReservedScope);
        }
        if self
            .high_water
            .get(&scope)
            .copied()
            .is_some_and(|current| generation <= current)
        {
            return Err(UserContentApplyFailure::StaleGeneration);
        }
        if !self.high_water.contains_key(&scope)
            && self
                .high_water
                .keys()
                .filter(|scope| matches!(scope, ContentScope::Profile(_)))
                .count()
                >= zephium_core::session::MAX_SESSION_PROFILES
        {
            return Err(UserContentApplyFailure::TooManyScopes);
        }
        self.high_water.insert(scope, generation);
        Ok(())
    }

    fn validate_replacement(
        &self,
        scope: ContentScope,
        content: &UserContent,
    ) -> Result<(), UserContentApplyFailure> {
        content.validate()?;
        let candidate_budget = content
            .retained_budget_bytes()
            .ok_or(UserContentApplyFailure::TotalRetainedTooLarge)?;
        let current_budget = self
            .scopes
            .values()
            .try_fold(0_usize, |total, entry| {
                total.checked_add(entry.retained_budget_bytes)
            })
            .ok_or(UserContentApplyFailure::ProcessBudgetExceeded)?;
        let replaced_budget = self
            .scopes
            .get(&scope)
            .map_or(0, |entry| entry.retained_budget_bytes);
        if current_budget
            .checked_sub(replaced_budget)
            .and_then(|bytes| bytes.checked_add(candidate_budget))
            .is_none_or(|bytes| {
                bytes > zephium_core::ports::engine::MAX_USER_CONTENT_RETAINED_BYTES_PROCESS
            })
        {
            return Err(UserContentApplyFailure::ProcessBudgetExceeded);
        }
        let host_only_refusals = content
            .scripts
            .iter()
            .filter(|script| script.owner == ScriptOwner::Builtin)
            .map(|script| UserScriptRefusal {
                registration: script.key(),
                reason: UserScriptRefusalReason::HostOnlyOwner,
            })
            .chain(
                content
                    .styles
                    .iter()
                    .filter(|style| style.owner == ScriptOwner::Builtin)
                    .map(|style| UserScriptRefusal {
                        registration: style.key(),
                        reason: UserScriptRefusalReason::HostOnlyOwner,
                    }),
            )
            .collect::<Vec<_>>();
        if !host_only_refusals.is_empty() {
            return Err(UserContentApplyFailure::Scripts(host_only_refusals));
        }
        validate_reserved_ids(content)?;
        Ok(())
    }

    fn validate_initial_global(content: &UserContent) -> Result<(), UserContentApplyFailure> {
        content.validate()?;
        let invalid_scope_refusals = content
            .scripts
            .iter()
            .filter(|script| script.owner != ScriptOwner::Builtin)
            .map(|script| UserScriptRefusal {
                registration: script.key(),
                reason: UserScriptRefusalReason::InvalidScope,
            })
            .chain(
                content
                    .styles
                    .iter()
                    .filter(|style| style.owner != ScriptOwner::Builtin)
                    .map(|style| UserScriptRefusal {
                        registration: style.key(),
                        reason: UserScriptRefusalReason::InvalidScope,
                    }),
            )
            .collect::<Vec<_>>();
        if !invalid_scope_refusals.is_empty() {
            return Err(UserContentApplyFailure::Scripts(invalid_scope_refusals));
        }
        validate_reserved_ids(content)?;
        let refusals = platform_refusals(content);
        if refusals.is_empty() {
            Ok(())
        } else {
            Err(UserContentApplyFailure::Scripts(refusals))
        }
    }

    pub(super) fn remove_profile(&mut self, profile: zephium_core::ids::ProfileId) {
        self.languages.remove(&profile);
        self.scopes.remove(&ContentScope::Profile(profile));
        self.high_water.remove(&ContentScope::Profile(profile));
    }

    fn commit(
        &mut self,
        scope: ContentScope,
        generation: UserContentGeneration,
        content: UserContent,
    ) {
        let retained_budget_bytes = content
            .retained_budget_bytes()
            .expect("validated user content has a bounded retained-memory charge");
        let mut scripts = content.scripts;
        scripts.extend(content.styles.iter().map(style_script));
        self.scopes.insert(
            scope,
            ScopedUserContent {
                generation,
                scripts,
                retained_budget_bytes,
            },
        );
    }

    #[cfg(test)]
    fn replace(
        &mut self,
        scope: ContentScope,
        generation: UserContentGeneration,
        content: UserContent,
    ) -> Result<(), UserContentApplyFailure> {
        self.admit_generation(scope, generation)?;
        self.validate_replacement(scope, &content)?;
        self.commit(scope, generation, content);
        Ok(())
    }

    pub(super) fn with_initial_global(
        generation: UserContentGeneration,
        content: UserContent,
    ) -> Result<Self, UserContentApplyFailure> {
        Self::validate_initial_global(&content)?;
        let mut registry = Self::default();
        registry.high_water.insert(ContentScope::Global, generation);
        registry.commit(ContentScope::Global, generation, content);
        Ok(registry)
    }

    fn scripts_for(&self, partition: Partition) -> Vec<UserScript> {
        let scopes = [
            ContentScope::Global,
            ContentScope::Profile(partition.profile()),
        ]
        .map(|scope| self.scopes.get(&scope));
        let capacity = PROTECTED_SCRIPT_SPECS.len()
            + scopes
                .iter()
                .flatten()
                .map(|entry| entry.scripts.len())
                .sum::<usize>();
        let mut out = Vec::with_capacity(capacity);
        out.extend(protected_scripts().iter().cloned());
        out.extend(self.languages.get(&partition.profile()).cloned());
        for entry in scopes.into_iter().flatten() {
            out.extend(entry.scripts.iter().cloned());
        }
        out
    }
}

fn validate_reserved_ids(content: &UserContent) -> Result<(), UserContentApplyFailure> {
    let reserved_refusals: Vec<_> = content
        .scripts
        .iter()
        .map(UserScript::key)
        .chain(content.styles.iter().map(UserStyle::key))
        .filter(|key| key.owner == ScriptOwner::Builtin && is_protected_builtin_id(key.id))
        .map(|registration| UserScriptRefusal {
            registration,
            reason: UserScriptRefusalReason::ProtectedRegistration,
        })
        .collect();
    if !reserved_refusals.is_empty() {
        return Err(UserContentApplyFailure::Scripts(reserved_refusals));
    }
    Ok(())
}

fn platform_refusals(content: &UserContent) -> Vec<UserScriptRefusal> {
    content
        .scripts
        .iter()
        .filter_map(|script| {
            crate::platform::imp::user_script_refusal(script).map(|reason| UserScriptRefusal {
                registration: script.key(),
                reason,
            })
        })
        .chain(content.styles.iter().filter_map(|style| {
            crate::platform::imp::user_style_refusal(style).map(|reason| UserScriptRefusal {
                registration: style.key(),
                reason,
            })
        }))
        .collect()
}

impl EngineHost {
    pub(crate) fn page_languages(
        &mut self,
        profile: zephium_core::ids::ProfileId,
        language: &str,
        spelling: bool,
    ) {
        let mut source = String::new();
        if language != "system" && zephium_core::preferences::LANGUAGES.contains(&language) {
            source.push_str(&format!(r#"(()=>{{const tag='{language}',list=Object.freeze([tag,...navigator.languages.filter(v=>v!==tag)]);
                Object.defineProperties(navigator,{{language:{{get:()=>tag}},languages:{{get:()=>list}}}});}})();"#));
        }
        if !spelling {
            source.push_str("document.addEventListener('DOMContentLoaded',()=>{document.documentElement.spellcheck=false},{once:true});");
        }
        let languages = &mut self.user_content.languages;
        if source.is_empty() {
            if languages.remove(&profile).is_none() {
                return;
            }
        } else if languages.contains_key(&profile)
            || languages.len() < zephium_core::session::MAX_SESSION_PROFILES
        {
            languages.insert(profile, builtin_script(7, &source, true));
        }
        if self
            .spare
            .as_ref()
            .is_some_and(|s| s.partition.profile() == profile)
        {
            self.spare = None;
        }
    }

    pub(super) fn scripts_for(&self, partition: Partition) -> Vec<UserScript> {
        self.user_content.scripts_for(partition)
    }

    pub(crate) fn set_user_content(
        &mut self,
        scope: ContentScope,
        generation: UserContentGeneration,
        content: UserContent,
    ) {
        let previous = self.user_content.generation(scope);
        let affects_live_view = self
            .partitions
            .values()
            .copied()
            .any(|partition| match scope {
                ContentScope::Global => true,
                ContentScope::Profile(profile) => partition.profile() == profile,
            });
        let result = self
            .user_content
            .admit_generation(scope, generation)
            .and_then(|()| self.user_content.validate_replacement(scope, &content))
            .and_then(|()| {
                let refusals = platform_refusals(&content);
                if !refusals.is_empty() {
                    return Err(UserContentApplyFailure::Scripts(refusals));
                }
                if affects_live_view {
                    // Phase 1's platform mutation adapters replace this typed
                    // refusal. Retaining is the only truthful result until
                    // every affected live controller can be changed atomically
                    // without losing protected registrations.
                    return Err(UserContentApplyFailure::UnsupportedPlatform);
                }
                // A matching spare is disposable and cannot retain the prior
                // registration set. An unrelated profile's spare is unaffected
                // by a profile-scoped replacement and need not be churned.
                let spare_is_affected = self.spare.as_ref().is_some_and(|spare| match scope {
                    ContentScope::Global => true,
                    ContentScope::Profile(profile) => spare.partition.profile() == profile,
                });
                if spare_is_affected {
                    self.spare = None;
                }
                self.user_content.commit(scope, generation, content);
                Ok(())
            });
        let settlement = match result {
            Ok(()) => UserContentSettlement::Applied { generation },
            Err(failure) => match previous {
                Some(generation) => UserContentSettlement::Retained {
                    generation,
                    failure,
                },
                None => UserContentSettlement::Unavailable { failure },
            },
        };
        self.sink.emit(EngineEvent::UserContentSettled {
            scope,
            requested: generation,
            settlement,
        });
    }

    pub(crate) fn set_shortcuts(&mut self, shortcuts: Vec<Shortcut>) {
        *self
            .shortcuts
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = shortcuts;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zephium_core::ids::{ExtensionInstallId, ProfileId, UserscriptId};
    use zephium_core::ports::engine::{ScriptPrincipal, UserScriptRefusalReason};

    #[test]
    fn windows_passkey_upgrade_guard_rejects_before_ipc_and_preserves_explicit_webauthn() {
        let output = std::process::Command::new("node")
            .arg("-e")
            .arg(
                r#"
const assert = require('node:assert/strict');
const vm = require('node:vm');
const source = process.argv[1];
function fixture(capabilities = true) {
  const requests = [];
  const failure = new Error('native failure');
  class CredentialsContainer {
    create(options) {
      try {
        assert.equal(this, credentials);
        if (options !== undefined && options !== null && typeof options !== 'object' && typeof options !== 'function') throw new TypeError();
        // WebIDL converts the dictionary before sending MakeCredential IPC.
        const value = options?.mediation;
        if (typeof value === 'symbol') throw new TypeError();
        const mediation = value === undefined ? 'optional' : String(value);
        if (!['optional', 'required', 'silent', 'conditional'].includes(mediation)) throw new TypeError();
        const publicKey = options?.publicKey;
        if (!publicKey) throw new TypeError();
        requests.push({mediation, publicKey, signal: options?.signal});
        return Promise.resolve(publicKey);
      } catch (error) { return Promise.reject(error); }
    }
    get(options) { assert.equal(this, credentials); return Promise.resolve(options); }
  }
  const credentials = new CredentialsContainer();
  class PublicKeyCredential {}
  const nativeCapabilities = {conditionalCreate: true, conditionalGet: true, hybridTransport: true};
  if (capabilities) PublicKeyCredential.getClientCapabilities = function (fail) {
    assert.equal(this, PublicKeyCredential);
    return fail ? Promise.reject(failure) : Promise.resolve(nativeCapabilities);
  };
  const context = vm.createContext({CredentialsContainer, PublicKeyCredential, DOMException});
  vm.runInContext(source, context);
  return {credentials, CredentialsContainer, PublicKeyCredential, nativeCapabilities, requests, failure};
}
(async () => {
  const f = fixture();
  const publicKey = {challenge: new Uint8Array([1]), rp: {id: 'example.test'}};
  for (const mediation of ['conditional', {toString: () => 'conditional'}]) {
    await assert.rejects(f.credentials.create(Object.freeze({mediation, publicKey})), {name: 'NotSupportedError'});
  }
  assert.equal(f.requests.length, 0, 'conditional requests must never reach browser IPC');
  const capabilities = await f.PublicKeyCredential.getClientCapabilities();
  assert.equal(capabilities.conditionalCreate, false);
  assert.equal(capabilities.conditionalGet, true);
  assert.equal(capabilities.hybridTransport, true);
  assert.equal(f.nativeCapabilities.conditionalCreate, true, 'do not mutate native capability objects');
  await assert.rejects(f.PublicKeyCredential.getClientCapabilities(true), error => error === f.failure);
  const signal = new AbortController().signal;
  for (const mediation of [undefined, 'optional', 'required', 'silent']) {
    assert.equal(await f.credentials.create(Object.freeze({mediation, publicKey, signal})), publicKey);
    assert.equal(f.requests.at(-1).signal, signal);
    assert.equal(f.requests.at(-1).mediation, mediation ?? 'optional');
  }
  let reads = 0, conversions = 0;
  const options = Object.freeze({
    get mediation() {
      assert.equal(this, options);
      reads++;
      return {toString() { conversions++; return 'required'; }};
    }, publicKey
  });
  assert.equal(await f.credentials.create(options), publicKey);
  assert.equal(reads, 1);
  assert.equal(conversions, 1);
  const getOptions = {publicKey, mediation: 'conditional', signal};
  assert.equal(await f.credentials.get(getOptions), getOptions, 'conditional sign-in stays native');
  for (const options of [undefined, null, 42, 'bad', {}, {mediation: Symbol()}, {mediation: 'invalid'}]) {
    await assert.rejects(f.credentials.create(options), {name: 'TypeError'});
  }
  await assert.rejects(f.credentials.create({get mediation() { throw f.failure; }}), error => error === f.failure);
  await assert.rejects(f.CredentialsContainer.prototype.create.call({}, {publicKey}));
  const oldRuntime = fixture(false);
  await assert.rejects(oldRuntime.credentials.create({publicKey, mediation: 'conditional'}), {name: 'NotSupportedError'});
  vm.runInNewContext(source, {}); // Insecure documents have no WebAuthn globals.
})().catch(error => { console.error(error); process.exitCode = 1; });
"#,
            )
            .arg(WINDOWS_PASSKEY_UPGRADE_GUARD_JS)
            .output()
            .expect("Node runs the passkey compatibility regression");
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    fn passkey_upgrade_guard_is_windows_only_and_covers_every_frame_at_document_start() {
        let scripts =
            UserContentRegistry::default().scripts_for(Partition::Persistent(ProfileId::from(17)));
        let guard = scripts
            .iter()
            .find(|script| script.source.as_ref() == WINDOWS_PASSKEY_UPGRADE_GUARD_JS);
        if cfg!(target_os = "windows") {
            let guard = guard.expect("Windows content installs the passkey guard");
            assert_eq!(guard.run_at, RunAt::DocumentStart);
            assert_eq!(guard.world, World::Page);
            assert!(guard.all_frames);
        } else {
            assert!(guard.is_none());
        }
    }

    #[cfg(any(target_os = "windows", target_os = "macos"))]
    #[test]
    fn extension_window_removal_guard_covers_every_windows_frame_at_document_start() {
        let scripts =
            UserContentRegistry::default().scripts_for(Partition::Persistent(ProfileId::from(17)));
        let guard = scripts
            .iter()
            .find(|script| script.source.as_ref() == zephium_webext::windows::WINDOW_REMOVE_SCRIPT);
        if cfg!(target_os = "windows") {
            let guard = guard.expect("Windows content installs the window removal guard");
            assert_eq!(guard.run_at, RunAt::DocumentStart);
            assert_eq!(guard.world, World::Page);
            assert!(guard.all_frames);
        } else {
            assert!(guard.is_none());
        }
    }

    fn generation(value: u64) -> UserContentGeneration {
        UserContentGeneration::new(value).unwrap()
    }

    fn test_script(id: u128) -> UserScript {
        let principal = ScriptPrincipal::Userscript(UserscriptId::from(id + 100));
        UserScript {
            id: ScriptId::from(id),
            owner: ScriptOwner::Principal(principal),
            source: "globalThis.__zephium_test__ = true".into(),
            world: World::Isolated(principal),
            matches: MatchSet::all_urls(),
            run_at: RunAt::DocumentStart,
            all_frames: false,
        }
    }

    #[test]
    fn protected_registrations_survive_every_registry_transition() {
        let profile = ProfileId::from(17);
        let partition = Partition::Persistent(profile);
        let mut registry = UserContentRegistry::default();

        for (generation, scripts) in [
            (1, vec![test_script(10)]),
            (2, vec![test_script(11), test_script(12)]),
            (3, Vec::new()),
        ] {
            registry
                .replace(
                    ContentScope::Profile(profile),
                    self::generation(generation),
                    UserContent {
                        scripts,
                        styles: Vec::new(),
                    },
                )
                .unwrap();
            let resolved = registry.scripts_for(partition);
            let expected = PROTECTED_SCRIPT_SPECS
                .iter()
                .map(|spec| ScriptId::from(spec.id))
                .collect::<Vec<_>>();
            assert_eq!(
                resolved
                    .iter()
                    .take(PROTECTED_SCRIPT_SPECS.len())
                    .map(|script| script.id)
                    .collect::<Vec<_>>(),
                expected
            );
            for (index, spec) in PROTECTED_SCRIPT_SPECS.iter().enumerate() {
                assert_eq!(resolved[index].run_at, RunAt::DocumentStart);
                assert_eq!(resolved[index].world, World::Page);
                assert_eq!(resolved[index].all_frames, spec.all_frames);
                assert_eq!(
                    resolved
                        .iter()
                        .filter(|script| script.id == ScriptId::from(spec.id))
                        .map(|script| script.source.as_ref())
                        .collect::<Vec<_>>(),
                    vec![spec.source]
                );
            }
        }
    }

    #[test]
    fn every_protected_descriptor_reserves_its_builtin_registration_id() {
        for spec in PROTECTED_SCRIPT_SPECS {
            let mut protected = test_script(spec.id);
            protected.owner = ScriptOwner::Builtin;
            protected.world = World::Page;
            let protected_key = protected.key();
            let failure = UserContentRegistry::with_initial_global(
                generation(1),
                UserContent {
                    scripts: vec![protected],
                    styles: Vec::new(),
                },
            )
            .err()
            .unwrap();
            assert!(matches!(
                failure,
                UserContentApplyFailure::Scripts(refusals)
                    if refusals.iter().any(|refusal| refusal.registration == protected_key
                        && refusal.reason == UserScriptRefusalReason::ProtectedRegistration)
            ));
        }
    }

    #[test]
    fn protected_numeric_ids_remain_available_to_distinct_principals() {
        let profile = ProfileId::from(18);
        let mut registry = UserContentRegistry::default();
        let scripts = PROTECTED_SCRIPT_SPECS
            .iter()
            .map(|spec| test_script(spec.id))
            .collect();
        registry
            .replace(
                ContentScope::Profile(profile),
                generation(1),
                UserContent {
                    scripts,
                    styles: Vec::new(),
                },
            )
            .unwrap();

        let resolved = registry.scripts_for(Partition::Persistent(profile));
        for spec in PROTECTED_SCRIPT_SPECS {
            assert_eq!(
                resolved
                    .iter()
                    .filter(|script| script.id == ScriptId::from(spec.id))
                    .count(),
                2
            );
        }
    }

    #[test]
    fn stale_or_invalid_replacement_retains_the_prior_generation() {
        let profile = ProfileId::from(19);
        let mut registry = UserContentRegistry::default();
        registry
            .replace(
                ContentScope::Profile(profile),
                generation(2),
                UserContent {
                    scripts: vec![test_script(20)],
                    styles: Vec::new(),
                },
            )
            .unwrap();
        assert_eq!(
            registry.replace(
                ContentScope::Profile(profile),
                generation(2),
                UserContent::default(),
            ),
            Err(UserContentApplyFailure::StaleGeneration)
        );
        assert_eq!(
            registry.generation(ContentScope::Profile(profile)),
            Some(generation(2))
        );
        assert!(registry
            .scripts_for(Partition::Persistent(profile))
            .iter()
            .any(|script| script.id == ScriptId::from(20)));
    }

    #[test]
    fn runtime_scope_and_owner_authority_are_fail_closed() {
        let profile = ProfileId::from(20);
        let mut registry = UserContentRegistry::default();
        assert_eq!(
            registry.replace(ContentScope::Global, generation(1), UserContent::default()),
            Err(UserContentApplyFailure::ReservedScope)
        );

        let host_script = builtin_script(100, "globalThis.hostOnly = true", false);
        let host_key = host_script.key();
        let failure = registry
            .replace(
                ContentScope::Profile(profile),
                generation(1),
                UserContent {
                    scripts: vec![host_script],
                    styles: Vec::new(),
                },
            )
            .unwrap_err();
        assert!(matches!(
            failure,
            UserContentApplyFailure::Scripts(refusals)
                if refusals == vec![UserScriptRefusal {
                    registration: host_key,
                    reason: UserScriptRefusalReason::HostOnlyOwner,
                }]
        ));
    }

    #[test]
    fn initial_global_rejects_principal_content() {
        let principal = test_script(101);
        let key = principal.key();
        let failure = UserContentRegistry::with_initial_global(
            generation(1),
            UserContent {
                scripts: vec![principal],
                styles: Vec::new(),
            },
        )
        .err()
        .unwrap();
        assert!(matches!(
            failure,
            UserContentApplyFailure::Scripts(refusals)
                if refusals == vec![UserScriptRefusal {
                    registration: key,
                    reason: UserScriptRefusalReason::InvalidScope,
                }]
        ));
    }

    #[test]
    fn profile_scope_capacity_is_bounded_and_removal_releases_it() {
        let mut registry = UserContentRegistry::default();
        for value in 1..=zephium_core::session::MAX_SESSION_PROFILES as u128 {
            registry
                .replace(
                    ContentScope::Profile(ProfileId::from(value)),
                    generation(1),
                    UserContent::default(),
                )
                .unwrap();
        }
        let extra = ProfileId::from(10_000);
        assert_eq!(
            registry.replace(
                ContentScope::Profile(extra),
                generation(1),
                UserContent::default(),
            ),
            Err(UserContentApplyFailure::TooManyScopes)
        );

        let released = ProfileId::from(1);
        registry.remove_profile(released);
        assert_eq!(registry.generation(ContentScope::Profile(released)), None);
        registry
            .replace(
                ContentScope::Profile(extra),
                generation(2),
                UserContent::default(),
            )
            .unwrap();
    }

    #[test]
    fn failed_newer_candidate_advances_the_generation_high_water_mark() {
        let profile = ProfileId::from(21);
        let mut registry = UserContentRegistry::default();
        registry
            .replace(
                ContentScope::Profile(profile),
                generation(2),
                UserContent {
                    scripts: vec![test_script(200)],
                    styles: Vec::new(),
                },
            )
            .unwrap();
        let failure = registry
            .replace(
                ContentScope::Profile(profile),
                generation(4),
                UserContent {
                    scripts: vec![builtin_script(201, "void 0", false)],
                    styles: Vec::new(),
                },
            )
            .unwrap_err();
        assert!(matches!(failure, UserContentApplyFailure::Scripts(_)));
        assert_eq!(
            registry.replace(
                ContentScope::Profile(profile),
                generation(3),
                UserContent::default(),
            ),
            Err(UserContentApplyFailure::StaleGeneration)
        );
        assert_eq!(
            registry.generation(ContentScope::Profile(profile)),
            Some(generation(2))
        );
    }

    #[test]
    fn immutable_host_sources_are_shared_across_view_snapshots() {
        let registry = UserContentRegistry::with_initial_global(
            generation(1),
            UserContent {
                scripts: Vec::new(),
                styles: vec![UserStyle {
                    id: ScriptId::from(4),
                    owner: ScriptOwner::Builtin,
                    css: "html { color: black; }".into(),
                    matches: MatchSet::all_urls(),
                    all_frames: true,
                }],
            },
        )
        .unwrap();
        let partition = Partition::Persistent(ProfileId::from(22));
        let first = registry.scripts_for(partition);
        let second = registry.scripts_for(partition);
        let private = registry.scripts_for(Partition::Ephemeral(ProfileId::from(23)));
        for index in 0..PROTECTED_SCRIPT_SPECS.len() {
            assert!(std::sync::Arc::ptr_eq(
                &first[index].source,
                &second[index].source
            ));
            assert!(std::sync::Arc::ptr_eq(
                &first[index].source,
                &private[index].source
            ));
            assert_eq!(first[index].owner, ScriptOwner::Builtin);
            assert_eq!(
                first[index].all_frames,
                PROTECTED_SCRIPT_SPECS[index].all_frames
            );
        }
        let first_style = first
            .iter()
            .find(|script| script.id == ScriptId::from(4))
            .unwrap();
        let second_style = second
            .iter()
            .find(|script| script.id == ScriptId::from(4))
            .unwrap();
        assert!(std::sync::Arc::ptr_eq(
            &first_style.source,
            &second_style.source
        ));
    }

    #[test]
    fn retained_registry_has_a_hard_process_budget() {
        use zephium_core::ports::engine::{
            ScriptPrincipal, MAX_USER_CONTENT_RETAINED_BYTES_PROCESS, MAX_USER_SCRIPT_BYTES,
        };

        let source: std::sync::Arc<str> = "x".repeat(MAX_USER_SCRIPT_BYTES).into();
        let make_content = |seed: u128| {
            let mut scripts = Vec::new();
            for owner_index in 0..4_u128 {
                let principal = ScriptPrincipal::Extension(ExtensionInstallId::from(
                    seed * 100 + owner_index + 1,
                ));
                for script_index in 0..2_u128 {
                    scripts.push(UserScript {
                        id: ScriptId::from(owner_index * 10 + script_index + 1),
                        owner: ScriptOwner::Principal(principal),
                        source: source.clone(),
                        world: World::Isolated(principal),
                        matches: MatchSet::all_urls(),
                        run_at: RunAt::DocumentStart,
                        all_frames: false,
                    });
                }
            }
            UserContent {
                scripts,
                styles: Vec::new(),
            }
        };

        let sample = make_content(1);
        sample.validate().unwrap();
        let per_scope = sample.retained_budget_bytes().unwrap();
        let admitted = MAX_USER_CONTENT_RETAINED_BYTES_PROCESS / per_scope;
        assert!(admitted > 0);
        let mut registry = UserContentRegistry::default();
        for index in 0..admitted {
            registry
                .replace(
                    ContentScope::Profile(ProfileId::from(index as u128 + 1)),
                    generation(1),
                    make_content(index as u128 + 1),
                )
                .unwrap();
        }
        assert_eq!(
            registry.replace(
                ContentScope::Profile(ProfileId::from(admitted as u128 + 1)),
                generation(1),
                make_content(admitted as u128 + 1),
            ),
            Err(UserContentApplyFailure::ProcessBudgetExceeded)
        );
    }

    #[test]
    fn principal_content_is_refused_until_exact_pre_source_match_enforcement_exists() {
        let content = UserContent {
            scripts: vec![test_script(300)],
            styles: Vec::new(),
        };
        assert_eq!(
            platform_refusals(&content),
            vec![UserScriptRefusal {
                registration: content.scripts[0].key(),
                #[cfg(target_os = "windows")]
                reason: UserScriptRefusalReason::UnsupportedWorld,
                #[cfg(not(target_os = "windows"))]
                reason: UserScriptRefusalReason::UnsupportedMatchSet,
            }]
        );
    }

    #[test]
    fn discard_bootstrap_bounds_and_attests_shadow_root_observation() {
        for required in [
            "MAX_SHADOW_ROOTS = 256",
            "Element.prototype",
            "originalAttachShadow",
            "elementProto.attachShadow !== wrappedAttachShadow",
            "rememberShadowRoot",
            "shadowRoots.length >= MAX_SHADOW_ROOTS",
            "Document.prototype.createTreeWalker",
            "new WeakReference(root)",
            "snapshotElements.length >= MAX_SNAPSHOT_ELEMENTS",
            "template[shadowrootmode]",
            "collect('input,textarea,select')",
            "callGetter(isContentEditable, host)",
            "collect('audio,video')",
        ] {
            assert!(
                DISCARD_SAFETY_BOOTSTRAP_JS.contains(required),
                "discard bootstrap lost required shadow-root invariant: {required}"
            );
        }
    }

    #[test]
    fn first_capture_waits_for_focus_and_renewals_follow_the_document() {
        let output = std::process::Command::new("node")
            .current_dir(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
            .arg("crates/zephium-engine/tests/capture.cjs")
            .output()
            .expect("Node runs the media hook tests");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    fn hidden_results_request_only_the_lazy_pictures_that_fit() {
        let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../scripts/test-results-snapshot.mjs");
        let output = std::process::Command::new("node")
            .arg("--test")
            .arg(script)
            .output()
            .expect("Node runs the results script tests");
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    fn html_extraction_uses_locked_intrinsics_and_a_bounded_primitive() {
        for required in [
            "var apply = Reflect.apply",
            "var slice = String.prototype.slice",
            "Object.getOwnPropertyDescriptor(Element.prototype, 'outerHTML')",
            "writable: false, configurable: false",
            "html.length > max ? '1' : '0'",
            "apply(slice, html, [0, max])",
        ] {
            assert!(
                EXTRACT_HTML_BOOTSTRAP_JS.contains(required),
                "HTML bootstrap lost native-bound invariant: {required}"
            );
        }
        assert!(!EXTRACT_HTML_JS.contains("return {"));
        assert_eq!(MAX_HTML_RESULT_BYTES, (MAX_HTML_CHARS + 1) * 6 + 2);
    }

    #[test]
    fn page_print_guard_locks_all_known_scripted_print_lookup_paths() {
        for required in [
            "apply(defineProperty, Object, [Window.prototype, 'print'",
            "apply(defineProperty, Object, [globalThis, 'print'",
            "apply(getOwnPropertyDescriptor, Object, [Document.prototype, 'execCommand'])",
            "apply(defineProperty, Object, [Document.prototype, 'execCommand'",
            "apply(defineProperty, Object, [document, 'execCommand'",
            "primitive = apply(string, undefined, [command])",
            "apply(trim, primitive",
            "apply(toLowerCase",
            "normalized === 'print'",
            "return apply(execCommand, this, [primitive",
            "writable: false",
            "configurable: false",
        ] {
            assert!(
                crate::PAGE_PRINT_DENY_SCRIPT.contains(required),
                "page print guard lost required invariant: {required}"
            );
        }
        assert!(!crate::PAGE_PRINT_DENY_SCRIPT.contains("window.print()"));
        assert!(!crate::PAGE_PRINT_DENY_SCRIPT.contains("apply(execCommand, this, arguments)"));
    }

    #[test]
    fn page_print_guard_coerces_exec_command_once_before_delegating() {
        // A hostile object may alternate its string conversion between a
        // harmless command and `print`. Authorize and delegate the exact same
        // captured primitive so Web IDL cannot invoke it a second time.
        assert_eq!(
            crate::PAGE_PRINT_DENY_SCRIPT
                .matches("apply(string, undefined, [command])")
                .count(),
            1
        );
        assert!(crate::PAGE_PRINT_DENY_SCRIPT
            .contains("return apply(execCommand, this, [primitive, arguments[1]"));
    }
}
