import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { runInNewContext } from 'node:vm';
import test from 'node:test';

const source = readFileSync(new URL('../crates/zephium-engine/src/platform/automatic_pip.js', import.meta.url), 'utf8');
function fixture() {
  const listeners = new Map();
  const doc = {
    defaultView: { innerWidth: 1200, innerHeight: 800 },
    pictureInPictureEnabled: true, pictureInPictureElement: null,
    nodes: [],
    createTreeWalker(root) {
      let index = 0;
      return { nextNode: () => root.nodes[index++] || null };
    },
    querySelectorAll(selector) { return this.nodes.filter(node => selector.split(',').includes(node.localName)); },
    querySelector: () => null,
    addEventListener() {}, removeEventListener() {},
    async exitPictureInPicture() {
      this.pictureInPictureElement = null;
      listeners.get('leavepictureinpicture')?.();
    },
  };
  const video = {
    ownerDocument: doc, localName: 'video', paused: false, ended: false, readyState: 4,
    currentSrc: 'https://example.com/video.mp4', currentTime: 1, duration: 120, playbackRate: 1,
    getRootNode: () => video.root || doc,
    play() { this.paused = false; }, pause() { this.paused = true; },
    muted: false, volume: 1, videoWidth: 640, videoHeight: 360,
    getBoundingClientRect: () => ({ x: 0, y: 0, left: 0, top: 0, right: 640, bottom: 360, width: 640, height: 360 }),
    async requestPictureInPicture() { doc.pictureInPictureElement = video; },
    addEventListener: (type, listener) => listeners.set(type, listener),
    removeEventListener: type => listeners.delete(type),
  };
  doc.nodes.push(video);
  return { doc, video, run: runInNewContext(source, { document: doc }) };
}
test('switch back closes only automatically opened PiP', async () => {
  const { doc, video, run } = fixture();
  assert.equal(await run('leave', 1), true);
  assert.equal(doc.pictureInPictureElement, video);
  await run('return', 2);
  assert.equal(doc.pictureInPictureElement, null);
  doc.pictureInPictureElement = video;
  assert.equal(await run('leave', 3), false);
  await run('return', 4);
  assert.equal(doc.pictureInPictureElement, video);
});
test('return during native entry cancels the late presentation', async () => {
  const { doc, video, run } = fixture();
  let finish;
  video.requestPictureInPicture = () => new Promise(resolve => { finish = () => { doc.pictureInPictureElement = video; resolve(); }; });
  const entering = run('leave', 1);
  await run('return', 2);
  finish();
  assert.equal(await entering, false);
  assert.equal(doc.pictureInPictureElement, null);
  assert.equal(await run('leave', 1), false);
});
test('manual dismissal is respected until returning to the tab', async () => {
  const { doc, run } = fixture();
  await run('leave', 1);
  await doc.exitPictureInPicture();
  assert.equal(await run('leave', 2), false);
  await run('return', 3);
  assert.equal(await run('leave', 4), true);
});
test('rapid return and leave share a pending native entry', async () => {
  const { doc, video, run } = fixture();
  let finish;
  let calls = 0;
  video.requestPictureInPicture = () => new Promise(resolve => {
    calls++;
    finish = () => { doc.pictureInPictureElement = video; resolve(); };
  });
  const entering = run('leave', 1);
  await run('return', 2);
  await run('leave', 3);
  finish();
  assert.equal(await entering, true);
  assert.equal(calls, 1);
  assert.equal(doc.pictureInPictureElement, video);
  await run('return', 4);
  assert.equal(doc.pictureInPictureElement, null);
});
test('WebKit presentation uses the same ownership and return policy', async () => {
  const { doc, video, run } = fixture();
  doc.pictureInPictureEnabled = false;
  video.webkitPresentationMode = 'inline';
  video.webkitSupportsPresentationMode = mode => mode === 'picture-in-picture';
  video.webkitSetPresentationMode = mode => { video.webkitPresentationMode = mode; };
  assert.equal(await run('leave', 1), true);
  assert.equal(video.webkitPresentationMode, 'picture-in-picture');
  await run('return', 2);
  assert.equal(video.webkitPresentationMode, 'inline');
});
test('paused, muted, opted-out and fullscreen video never auto-opens', async () => {
  for (const key of ['paused', 'ended', 'muted', 'disablePictureInPicture']) {
    const { doc, video, run } = fixture();
    video[key] = true;
    assert.equal(await run('leave', 1), false, key);
    assert.equal(doc.pictureInPictureElement, null);
  }
  const { doc, run } = fixture();
  doc.fullscreenElement = {};
  assert.equal(await run('leave', 1), false);
});
test('native rejection leaves subsequent manual use available', async () => {
  const { doc, video, run } = fixture();
  video.requestPictureInPicture = async () => { throw new Error('policy denied'); };
  assert.equal(await run('leave', 1), false);
  doc.pictureInPictureElement = video;
  await run('return', 2);
  assert.equal(doc.pictureInPictureElement, video);
});

// Run the shared media chooser through the real watch and action scripts too.
const media = readFileSync(new URL('../crates/zephium-engine/src/host/media.rs', import.meta.url), 'utf8');
const rustScript = name => media.match(new RegExp(`const ${name}: &str = r#"([\\s\\S]*?)"#;`))[1];
const choose = rustScript('CHOOSE_JS');
const watchFrom = last => rustScript('MEDIA_WATCH_JS').replace('__CHOOSE__', choose).replace('__LAST__', JSON.stringify(last));
const watch = watchFrom(null);
const action = rustScript('MEDIA_ACTION_JS').replace('__CHOOSE__', choose);
function mediaContext(doc) {
  return { document: doc, navigator: {}, window: { setTimeout, clearTimeout } };
}

test('the first report skips listeners and a follow-up reuses the same roots', async () => {
  const { doc } = fixture();
  const context = mediaContext(doc);
  const walk = doc.createTreeWalker;
  let walks = 0, subscriptions = 0;
  const listening = new Map();
  doc.createTreeWalker = root => { walks++; return walk(root); };
  doc.addEventListener = (name, fn) => { subscriptions++; listening.set(name, fn); };
  doc.removeEventListener = name => listening.delete(name);

  const first = JSON.parse(await runInNewContext(watch, context));
  assert.equal(first.m.s, 1);
  assert.equal(walks, 1);
  assert.equal(subscriptions, 0);

  let flush;
  context.window.setTimeout = fn => { flush = fn; return 1; };
  const waiting = runInNewContext(watchFrom(first.k), context);
  assert.equal(walks, 2);
  assert.ok(listening.has('pause'));

  // The event can replace the player with one in a newly added frame.
  const next = fixture();
  next.video.paused = true;
  doc.nodes = [{ localName: 'iframe', contentDocument: next.doc }];
  listening.get('pause')({ type: 'pause' });
  flush();
  assert.equal(JSON.parse(await waiting).m.s, 0);
  assert.equal(listening.size, 0);
});

function trackListeners(target) {
  const listeners = new Map();
  target.addEventListener = (name, fn) => listeners.set(name, fn);
  target.removeEventListener = name => listeners.delete(name);
  return listeners;
}

for (const kind of ['shadow', 'frame']) {
  test(`an unchanged report follows a replacement ${kind} player and releases the old one`, async () => {
    const { doc, root } = insideShadow();
    const { doc: frame, video: player } = fixture();
    const next = kind === 'shadow' ? shadow(doc, [player]) : frame;
    player.ownerDocument = next.ownerDocument || next;
    player.root = next;
    const original = trackListeners(root), replacement = trackListeners(next);
    let subscriptions = 0, flush;
    doc.addEventListener = () => subscriptions++;
    const context = mediaContext(doc);
    context.window.setTimeout = fn => { flush = fn; return 1; };
    const initial = JSON.parse(await runInNewContext(watch, context));
    const waiting = runInNewContext(watchFrom(initial.k), context);
    const count = subscriptions;
    assert.ok(original.has('pause'));
    original.get('pause')({ type: 'pause' });
    doc.nodes = [kind === 'shadow'
      ? { localName: 'div', shadowRoot: next }
      : { localName: 'iframe', contentDocument: next }];
    flush();

    assert.equal(original.size, 0);
    assert.equal(subscriptions, count);
    assert.ok(replacement.has('seeked'));
    player.currentTime = 42;
    replacement.get('seeked')({ type: 'seeked' });
    flush();
    assert.equal(JSON.parse(await waiting).m.p, 42);
    assert.equal(replacement.size, 0);
    assert.equal(context.window.__zephium_media_stop__, undefined);
  });
}

for (const failure of ['read', 'subscribe']) {
  test(`a failed ${failure} during an event releases the media watch`, async () => {
    const { doc } = fixture();
    const context = mediaContext(doc);
    const listeners = trackListeners(doc);
    let flush;
    context.window.setTimeout = fn => { flush = fn; return 1; };
    const initial = JSON.parse(await runInNewContext(watch, context));
    const waiting = runInNewContext(watchFrom(initial.k), context);
    listeners.get('emptied')({ type: 'emptied' });
    const extra = shadow(doc), partial = trackListeners(extra);
    const lost = () => { throw new Error('document gone'); };
    if (failure === 'read') doc.createTreeWalker = lost;
    else {
      doc.nodes.push({ localName: 'div', shadowRoot: extra });
      extra.addEventListener = (name, fn) => partial.size ? lost() : partial.set(name, fn);
    }
    flush();
    assert.equal(listeners.size, 0);
    assert.equal(partial.size, 0);
    assert.equal(await waiting, null);
    assert.equal(context.window.__zephium_media_stop__, undefined);
  });
}

for (const type of ['pause', 'seeked']) {
  test(`a follow-up watch catches ${type} while reading the report`, async () => {
    const { doc, video } = fixture();
    const context = mediaContext(doc);
    const first = JSON.parse(await runInNewContext(watch, context));
    const listening = new Map();
    doc.addEventListener = (name, fn) => listening.set(name, fn);
    doc.removeEventListener = name => listening.delete(name);
    let flush;
    context.window.setTimeout = fn => { flush = fn; return 1; };
    Object.defineProperty(video, 'currentTime', {
      configurable: true,
      get() {
        Object.defineProperty(video, 'currentTime', { value: 42 });
        if (type === 'pause') video.paused = true;
        listening.get(type)?.({ type });
        return 42;
      },
    });

    const waiting = runInNewContext(watchFrom(first.k), context);
    assert.equal(typeof flush, 'function');
    flush();
    const report = JSON.parse(await waiting);
    assert.equal(report.m.s, type === 'pause' ? 0 : 1);
    assert.equal(report.m.p, 42);
    assert.equal(listening.size, 0);
  });
}

test('a paused picture-in-picture video is still the watched player', async () => {
  const { doc, video } = fixture();
  const other = { ...video };
  doc.nodes = [other, video];
  doc.pictureInPictureElement = video;
  video.paused = true;
  video.currentTime = 0;
  const report = JSON.parse(await runInNewContext(watch, mediaContext(doc)));
  assert.equal(report.m.i, 1);
  assert.equal(report.m.s, 0);
  assert.equal(await runInNewContext(action, mediaContext(doc))('play', 0), true);
  assert.equal(video.paused, false);
});

test('an idle video with unavailable PiP state does not interrupt playback reports', async () => {
  const { doc, video } = fixture();
  doc.nodes.unshift({
    ...video, paused: true, currentTime: 0,
    getRootNode() { throw new Error('unavailable'); },
    get webkitPresentationMode() { throw new Error('unavailable'); },
  });
  assert.equal(JSON.parse(await runInNewContext(watch, mediaContext(doc))).m.s, 1);
});

test('a finished PiP video yields to playing media', async () => {
  const { doc, video } = fixture();
  const finished = { ...video, ended: true, paused: true };
  doc.nodes.unshift(finished);
  doc.pictureInPictureElement = finished;
  const report = JSON.parse(await runInNewContext(watch, mediaContext(doc)));
  assert.equal(report.m.s, 1);
  assert.equal(report.m.i, 0);
});

test('PiP measures only eligible videos and keeps the first largest player', async () => {
  const { doc, video, run } = fixture();
  const other = { ...video, async requestPictureInPicture() { doc.pictureInPictureElement = this; } };
  const preview = { ...video, paused: true, getBoundingClientRect: () => assert.fail('measured a preview') };
  const small = { ...other, getBoundingClientRect: () => ({ ...video.getBoundingClientRect(), width: 320 }) };
  doc.nodes = [preview, small, video, other];
  assert.equal(await run('leave', 1), true);
  assert.equal(doc.pictureInPictureElement, video);
});

test('PiP only reads the first 32 videos in each root', async () => {
  const { doc, video, run } = fixture();
  const videos = Array(32).fill({ ...video, paused: true });
  Object.defineProperty(videos, 32, { get: () => assert.fail('read video 33') });
  doc.querySelectorAll = selector => selector === 'video' ? videos : [];
  assert.equal(await run('leave', 1), false);
});

test('media watch and actions find frames after the shadow node budget is exhausted', async () => {
  const parent = fixture();
  const child = fixture();
  parent.doc.nodes = [
    ...Array.from({ length: 4096 }, () => ({ localName: 'div' })),
    { localName: 'iframe', contentDocument: child.doc },
  ];
  assert.equal(JSON.parse(await runInNewContext(watch, mediaContext(parent.doc))).m.s, 1);
  assert.equal(await runInNewContext(action, mediaContext(parent.doc))('pause', 0), true);
  assert.equal(child.video.paused, true);
});

test('automatic PiP finds frames after the shadow node budget is exhausted', async () => {
  const parent = fixture();
  const child = fixture();
  parent.doc.nodes = [
    ...Array.from({ length: 4096 }, () => ({ localName: 'div' })),
    { localName: 'iframe', contentDocument: child.doc },
  ];
  assert.equal(await parent.run('leave', 1), true);
  assert.equal(child.doc.pictureInPictureElement, child.video);
});

test('frame discovery stays bounded when frames are inaccessible or numerous', async () => {
  for (const kind of ['inaccessible', 'documents']) {
    const parent = fixture();
    const child = fixture();
    const frames = kind === 'inaccessible'
      ? Array.from({ length: 64 }, () => ({ localName: 'iframe', get contentDocument() { throw new Error('cross origin'); } }))
      : Array.from({ length: 7 }, () => ({ localName: 'iframe', contentDocument: { ...fixture().doc, nodes: [] } }));
    parent.doc.nodes = [...frames, { localName: 'iframe', contentDocument: child.doc }];
    assert.equal(await parent.run('leave', 1), false, kind);
    assert.equal(await runInNewContext(action, mediaContext(parent.doc))('pause', 0), false, kind);
  }
});
function shadow(doc, nodes = []) {
  return { ownerDocument: doc, nodes, querySelectorAll: doc.querySelectorAll,
    addEventListener() {}, removeEventListener() {} };
}
function insideShadow(depth = 1) {
  const f = fixture();
  f.doc.nodes = [];
  let root = f.doc;
  for (let i = 0; i < depth; i++) {
    const next = shadow(f.doc);
    const parent = root;
    const host = { localName: 'div', shadowRoot: next, getRootNode: () => parent };
    next.host = host;
    root.nodes.push(host);
    root = next;
  }
  root.nodes.push(f.video);
  f.video.root = root;
  return { ...f, root };
}

test('a detached video without a PiP element is not in PiP', async () => {
  const { doc, video } = fixture();
  video.root = video;
  assert.equal(JSON.parse(await runInNewContext(watch, mediaContext(doc))).m.i, 0);
});

test('switching PiP to a sibling under the same shadow host ends automatic ownership', async () => {
  const { doc, video, root, run } = insideShadow(2);
  video.requestPictureInPicture = async () => {
    root.pictureInPictureElement = video;
    doc.pictureInPictureElement = doc.nodes[0];
  };
  assert.equal(await run('leave', 1), true);
  assert.equal(JSON.parse(await runInNewContext(watch, mediaContext(doc))).m.i, 1);
  const other = { ...video, paused: true };
  root.nodes.push(other);
  root.pictureInPictureElement = other;
  await run('return', 2);
  assert.equal(doc.pictureInPictureElement, doc.nodes[0]);
});

test('open shadow media is watched, controlled and returned from automatic PiP', async () => {
  const { doc, video, run } = insideShadow(2);
  // Standard PiP retargets the document's element to the shadow host.
  video.requestPictureInPicture = async () => {
    doc.pictureInPictureElement = doc.nodes[0];
  };
  const context = mediaContext(doc);
  const act = runInNewContext(action, context);
  assert.equal(JSON.parse(await runInNewContext(watch, context)).m.s, 1);
  assert.equal(await act('pause', 0), true);
  assert.equal(video.paused, true);
  assert.equal(await act('play', 0), true);
  assert.equal(await run('leave', 1), true);
  assert.equal(JSON.parse(await runInNewContext(watch, context)).m.i, 1);
  await run('return', 2);
  assert.equal(doc.pictureInPictureElement, null);
  assert.equal(await act('pip', 0), true);
  assert.equal(doc.pictureInPictureElement, doc.nodes[0]);
  assert.equal(await act('pip', 0), true);
  assert.equal(doc.pictureInPictureElement, null);
});

test('shadow discovery is bounded by depth, nodes and root count in both scripts', async () => {
  for (const kind of ['depth', 'nodes', 'roots']) {
    const f = insideShadow(kind === 'depth' ? 9 : 1);
    if (kind === 'nodes') f.doc.nodes.unshift(...Array.from({ length: 4096 }, () => ({ localName: 'div' })));
    if (kind === 'roots') f.doc.nodes.unshift(...Array.from({ length: 64 }, () => ({ localName: 'div', shadowRoot: shadow(f.doc) })));
    assert.equal(await f.run('leave', 1), false, kind);
    assert.equal(await runInNewContext(action, mediaContext(f.doc))('pause', 0), false, kind);
    assert.equal(JSON.parse(await runInNewContext(watch, mediaContext(f.doc))).m, null, kind);
  }
  const f = insideShadow(8);
  assert.equal(await f.run('leave', 1), true, 'the last admitted depth is usable');
  assert.equal(await runInNewContext(action, mediaContext(f.doc))('pause', 0), true);
});

test('shadow players in same-origin frames work while inaccessible frames stay out of scope', async () => {
  const parent = fixture();
  const child = insideShadow();
  parent.doc.nodes = [
    { localName: 'iframe', get contentDocument() { throw new Error('cross origin'); } },
    { localName: 'iframe', contentDocument: child.doc },
    { localName: 'div', shadowRoot: null }, // A closed root is not exposed.
  ];
  assert.equal(await parent.run('leave', 1), true);
  assert.equal(child.doc.pictureInPictureElement, child.video);
  assert.equal(await runInNewContext(action, mediaContext(parent.doc))('pause', 0), true);
  assert.equal(child.video.paused, true);
  parent.doc.nodes.splice(1, 1);
  await parent.run('return', 2);
  assert.equal(await parent.run('leave', 3), false);
  assert.equal(await runInNewContext(action, mediaContext(parent.doc))('pause', 0), false);
});


test('WebKit shadow video keeps automatic ownership and media controls', async () => {
  const { doc, video, run } = insideShadow();
  doc.pictureInPictureEnabled = false;
  video.webkitPresentationMode = 'inline';
  video.webkitSupportsPresentationMode = mode => mode === 'picture-in-picture';
  video.webkitSetPresentationMode = mode => { video.webkitPresentationMode = mode; };
  assert.equal(await run('leave', 1), true);
  assert.equal(video.webkitPresentationMode, 'picture-in-picture');
  assert.equal(JSON.parse(await runInNewContext(watch, mediaContext(doc))).m.i, 1);
  await run('return', 2);
  assert.equal(video.webkitPresentationMode, 'inline');
  const act = runInNewContext(action, mediaContext(doc));
  assert.equal(await act('pip', 0), true);
  assert.equal(video.webkitPresentationMode, 'picture-in-picture');
  assert.equal(await act('pip', 0), true);
  assert.equal(video.webkitPresentationMode, 'inline');
});

test('fullscreen frames keep their videos out of automatic PiP until exit', async () => {
  for (const property of ['fullscreenElement', 'webkitFullscreenElement']) {
    const parent = fixture(), child = fixture();
    parent.doc.nodes = [{ localName: 'iframe', contentDocument: child.doc }];
    child.doc[property] = child.video;
    assert.equal(await parent.run('leave', 1), false, property);
    assert.equal(child.doc.pictureInPictureElement, null);
    await parent.run('return', 2);
    child.doc[property] = null;
    assert.equal(await parent.run('leave', 3), true);
    assert.equal(child.doc.pictureInPictureElement, child.video);
  }
});

test('fullscreen frames also exclude nested players until exit', async () => {
  const parent = fixture(), child = fixture(), nested = fixture();
  parent.doc.nodes = [{ localName: 'iframe', contentDocument: child.doc }];
  const frame = { localName: 'iframe', contentDocument: nested.doc };
  child.doc.nodes = [frame];
  child.doc.webkitFullscreenElement = frame;
  assert.equal(await parent.run('leave', 1), false);
  assert.equal(nested.doc.pictureInPictureElement, null);
  await parent.run('return', 2);
  child.doc.webkitFullscreenElement = null;
  assert.equal(await parent.run('leave', 3), true);
  assert.equal(nested.doc.pictureInPictureElement, nested.video);
});

test('native WebKit fullscreen in a frame stays intact without a document fullscreen element', async () => {
  const parent = fixture();
  const { doc, video } = fixture();
  parent.doc.nodes = [{ localName: 'iframe', contentDocument: doc }];
  doc.pictureInPictureEnabled = false;
  video.webkitPresentationMode = 'fullscreen';
  video.webkitSupportsPresentationMode = mode => mode === 'picture-in-picture';
  video.webkitSetPresentationMode = mode => { video.webkitPresentationMode = mode; };

  assert.equal(await parent.run('leave', 1), false);
  assert.equal(video.webkitPresentationMode, 'fullscreen');
  await parent.run('return', 2);
  video.webkitPresentationMode = 'inline';
  assert.equal(await parent.run('leave', 3), true);
  assert.equal(video.webkitPresentationMode, 'picture-in-picture');
});
