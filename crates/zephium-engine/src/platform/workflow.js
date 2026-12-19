// Fixed private-world reader. Page strings are data, never selectors or commands.
const workflowRecipe = (() => {
  "use strict";
  const controls = 'input,textarea,select,option,[contenteditable]:not([contenteditable=false]),[role=textbox],[role=combobox],[role=searchbox],[role=spinbutton]';
  const excluded = controls + ',iframe,frame,script,style,noscript,template';
  const headings = "h1,h2,h3,h4,h5,h6,dt,legend,caption,[role=heading]";
  const landmarks = "main,nav,aside,header,footer,section,[role=main],[role=navigation],[role=region]";
  const items = "li,tr,article,[role=row],[role=listitem],[data-item-id]";
  const lists = "ul,ol,table,[role=list],[role=grid],[role=table]";
  const buttons = "button,[role=button]";
  const ready = {state:"ready"};
  const stale = why => ({state:"stale",why});
  function refuse(why) { throw stale(why); }
  const clean = s => (s || "").trim().replace(/\s+/gu, " ");
  const short = s => s && s.length <= 120 ? clean(s) : "";
  const visible = e => e && e.checkVisibility({checkOpacity:true, checkVisibilityCSS:true}) && e.getClientRects().length;
  const bytes = s => new TextEncoder().encode(s).length;
  let deadline, headingCache, positions, rowKeys;
  function begin() {
    deadline = performance.now() + 100;
    headingCache = new Map();
    positions = new WeakMap();
    rowKeys = new WeakMap();
  }
  function budget() {
    if (performance.now() > deadline) refuse("time_limit");
  }

  // Skip whole subtrees before inspecting text nodes, including textarea defaults,
  // editable descendants and selected options. Never use a container's innerText.
  function readText(root, limit=8192) {
    if (!root || root.closest(excluded)) return "";
    let text = "";
    const walker = root.ownerDocument.createTreeWalker(root, 5, {
      acceptNode(n) {
        budget();
        if (n.nodeType === 1) return n.matches(excluded) ? 2 : 3;
        return visible(n.parentElement) ? 1 : 2;
      }
    });
    for (let n; text.length <= limit && (n=walker.nextNode());) {
      if (limit>=2048 && n.length>limit) refuse("too_large");
      const part = clean(n.substringData(0,limit+1));
      if (part) text += (text ? " " : "") + part;
    }
    return text;
  }

  const login = /^(?:sign[ -]?in|log[ -]?in|session expired|authentication required|please (?:sign|log) in)\b/i;
  const challenge = /^(?:just a moment|verify (?:that )?you|are you (?:a )?(?:robot|human)|checking your browser|captcha|security check|human verification)\b/i;
  function health(doc) {
    if (!doc?.body || doc.readyState !== "complete") refuse("not_ready");
    const nav = doc.defaultView.performance.getEntriesByType("navigation")[0];
    if (nav?.responseStatus >= 400) refuse("http_error");
    const title = clean(doc.title.slice(0,512));
    if (/^\/(?:login|signin)(\/|$)/i.test(doc.location.pathname) || login.test(title)) refuse("sign_in");
    if (/^\/(?:challenge|captcha)(\/|$)/i.test(doc.location.pathname) || challenge.test(title)) refuse("challenge");
    if (/^(?:[45]\d\d|access denied|forbidden|not found|error|unauthorized|service unavailable|no results)\b/i.test(title)) refuse("page_error");
    for (const field of doc.querySelectorAll('input[type=password],input[autocomplete=one-time-code]')) {
      budget();
      if (!visible(field)) continue;
      const form=field.closest("form");
      if (form && (form.closest('[aria-modal=true],dialog[open]') ||
          form.parentElement===doc.body || form.parentElement?.matches("main") && form.parentElement.children.length<=3))
        refuse("sign_in");
    }
    for (const e of doc.querySelectorAll('h1,dialog[open],[role=dialog],[aria-modal=true],iframe[src*="captcha"]')) {
      budget();
      if (!visible(e) || e.closest(controls)) continue;
      const r = e.getBoundingClientRect();
      const wall = e.matches("h1,[aria-modal=true],dialog[open]") ||
        r.width*r.height >= doc.defaultView.innerWidth*doc.defaultView.innerHeight*0.25;
      if (!wall) continue;
      if (e.matches("iframe")) refuse("challenge");
      const text = readText(e,180);
      if (login.test(text) || visible(e.querySelector('input[type=password],input[autocomplete=one-time-code]'))) refuse("sign_in");
      if (challenge.test(text)) refuse("challenge");
      if (/^(?:[45]\d\d|access denied|forbidden|unauthorized|service unavailable)\b/i.test(text)) refuse("page_error");
    }
  }

  function path(e) {
    const parts = [];
    for (; e && !e.matches("body,html") && parts.length < 8; e=e.parentElement) {
      if (!positions.has(e)) {
        const siblings = e.parentElement?.children || [e];
        for (let i=0; i<siblings.length; ++i) {
          budget();
          positions.set(siblings[i],i);
        }
      }
      parts.push(e.localName+"."+positions.get(e));
    }
    return parts.reverse().join("/");
  }

  function heading(e) {
    const doc = e.ownerDocument;
    if (!headingCache.has(doc)) headingCache.set(doc,doc.querySelectorAll(headings));
    const nodes = headingCache.get(doc);
    let lo=0, hi=nodes.length;
    while (lo<hi) {
      const mid=(lo+hi)>>>1;
      if (nodes[mid].compareDocumentPosition(e)&4) lo=mid+1;
      else hi=mid;
    }
    while (lo) {
      budget();
      const h=nodes[--lo];
      if (visible(h)) return short(readText(h,120));
    }
    return "";
  }

  // Keep opaque fingerprints of links and text, never URL parameters.
  function fingerprint(s) {
    if (!s) return "";
    let a=2166136261,b=5381;
    for (let i=0;i<s.length;++i) {
      const c=s.charCodeAt(i);
      a=Math.imul(a^c,16777619);
      b=Math.imul(b,33)^c;
    }
    return (a>>>0).toString(36)+"."+(b>>>0).toString(36);
  }
  function link(e) {
    const href=e?.getAttribute("href");
    if (!href || href.length>8192) return "";
    try {
      const url=new URL(href,e.ownerDocument.location.href);
      if (!/^https?:$/.test(url.protocol)) return "";
      for (const k of [...url.searchParams.keys()]) if (/^(utm_|gclid$|fbclid$)/i.test(k)) url.searchParams.delete(k);
      return fingerprint(url.href);
    } catch { return ""; }
  }
  function attr(e) {
    for (const name of ["data-item-id","data-id","data-testid","data-test","itemprop","name","title","alt"]) {
      const value=short(e.getAttribute(name));
      if (value) return name+"="+value;
    }
    return "";
  }
  function stableId(e) {
    const id=short(e.id);
    return /^(?::r[\da-z]+:|radix-:|react-aria-|headlessui-|[a-f\d]{8}-(?:[a-f\d]{4}-){3})/i.test(id) ? "" : id;
  }
  function key(e) {
    return e ? e.localName+":"+(stableId(e) || attr(e) || short(e.getAttribute("aria-label")) || short(e.getAttribute("role"))) : "";
  }
  function column(e) {
    const cell=e.closest("td,th");
    if (!cell) return "";
    const table=cell.closest("table");
    const header=table?.rows[0]?.cells[cell.cellIndex];
    const row=cell.parentElement.querySelector("th");
    return [header?.matches("th") && header!==cell ? readText(header,100) : "", row && row!==cell ? readText(row,100) : ""].join("|").replace(/^\|$/,"");
  }
  function itemName(row) {
    // When a row has a separate name and value, bind to the name. A bare
    // number, or a number embedded in a title, is not a stable name.
    for (const child of row.children) {
      budget();
      if (child.matches(excluded+",button,[role=button]") || !visible(child)) continue;
      const text=readText(child,160);
      if (/\p{L}/u.test(text) && !/^\d+\s/u.test(text)) return text;
    }
    return readText(row,240);
  }
  function itemKey(row) {
    if (!row) return "";
    if (rowKeys.has(row)) return rowKeys.get(row);
    const id=stableId(row) || short(row.getAttribute("data-item-id")) || short(row.getAttribute("data-id"));
    // A row's title link survives votes, ranks, new comments and sorting.
    let target="";
    for (const a of row.querySelectorAll("a[href]")) {
      budget();
      if (!a.closest(controls) && visible(a) && /\p{L}/u.test(readText(a,120))) {
        target=link(a);
        if (target) break;
      }
    }
    const name=id || target ? "" :
      readText(row.querySelector("th,h2,h3,h4,[role=heading]"),160) || itemName(row);
    const value=fingerprint(JSON.stringify([id,target,name]));
    rowKeys.set(row,value);
    return value;
  }
  function item(e) {
    const row=e.closest(items+",[data-id]");
    if (row) return row;
    // Many card grids use plain divs. Bind a metric to the enclosing
    // product link rather than to the slot where it first appeared.
    for (let p=e.parentElement; p && !p.matches(landmarks+",body,html"); p=p.parentElement) {
      budget();
      const neighbor=p.nextElementSibling || p.previousElementSibling;
      if (neighbor?.localName===p.localName && p.querySelector("a[href],h2,h3,h4")) return p;
    }
    return null;
  }
  function words(text) {
    return fingerprint(clean(text.replace(/[\d.,]+/gu," ")));
  }
  function describe(e,frames,top=0) {
    const list=e.matches(lists) || top;
    const row=list ? null : item(e);
    const text=list ? "" : readText(e,256);
    const label=short(e.getAttribute("aria-label")) || (e.matches(buttons) ? short(text) : "");
    const enclosing=e.parentElement?.closest("[id],[data-id],[data-testid],[aria-label]");
    let context=enclosing && enclosing!==row && !enclosing.matches(controls) ? key(enclosing) : "";
    const previous=e.previousElementSibling;
    if (!row && !list && !label && !stableId(e) && previous && visible(previous) &&
        !previous.matches(excluded) && !/\p{L}/u.test(text)) {
      const caption=readText(previous,100);
      if (/\p{L}/u.test(caption)) context+=":"+fingerprint(caption);
    }
    const evidence={
      attr:attr(e),role:short(e.getAttribute("role")),landmark:key(e.closest(landmarks)),
      item:itemKey(row),link:list ? "" : link(e.closest("a[href]")),
      words:words(text),column:column(e),context,top
    };
    return {frames,tag:e.localName,id:stableId(e),label,heading:heading(row || e),path:path(e),evidence};
  }
  function frameKey(e) {
    const d=e.contentDocument;
    if (!d || d.location.origin !== location.origin) refuse("frame");
    return JSON.stringify([short(e.id) || path(e),fingerprint(d.location.href)]);
  }
  function chain(e) {
    const frames=[];
    while (e.ownerDocument !== document) {
      e=e.ownerDocument.defaultView.frameElement;
      if (!e || frames.length===4) refuse("frame");
      frames.unshift(e);
    }
    return frames;
  }
  function hit(e,x,y) {
    for (let i=0; i<4 && e?.matches("iframe,frame"); ++i) {
      const r=e.getBoundingClientRect();
      x-=r.left+e.clientLeft; y-=r.top+e.clientTop;
      if (!e.contentDocument || e.contentDocument.location.origin!==location.origin) return e;
      e=e.contentDocument.elementFromPoint(x,y);
    }
    return e;
  }
  function eligible(e) {
    return e?.nodeType===1 && !e.matches("body,html,iframe,frame");
  }
  function parent(e) {
    if (!e) return null;
    return eligible(e.parentElement) ? e.parentElement : e.ownerDocument.defaultView.frameElement?.parentElement;
  }

  function inFrame(frames) {
    let doc=document;
    for (const key of frames) {
      let match;
      for (const f of doc.querySelectorAll("iframe,frame")) {
        budget();
        if (!f.contentDocument || f.contentDocument.location.origin!==location.origin || frameKey(f)!==key) continue;
        if (match) refuse("ambiguous");
        match=f.contentDocument;
      }
      if (!match) refuse("frame");
      doc=match;
      health(doc);
    }
    return doc;
  }
  function candidates(doc,want) {
    if (!/^[a-zA-Z][a-zA-Z0-9-]{0,63}$/.test(want.tag)) refuse("invalid_target");
    if (want.id) return doc.querySelectorAll('[id="'+CSS.escape(want.id)+'"]');
    const attr=want.evidence?.attr;
    if (attr) {
      const i=attr.indexOf("=");
      const name=attr.slice(0,i);
      if (!/^[a-z-]+$/.test(name)) refuse("invalid_target");
      return doc.querySelectorAll(want.tag+"["+name+'="'+CSS.escape(attr.slice(i+1))+'"]');
    }
    if (want.label) return doc.querySelectorAll(want.tag+"[aria-label],button,[role=button]");
    const landmark=want.evidence?.landmark;
    if (landmark) {
      const [tag,id]=landmark.split(":");
      if (id && /^[a-zA-Z][a-zA-Z0-9-]*$/.test(tag)) {
        const scope=doc.querySelectorAll(tag+'[id="'+CSS.escape(id)+'"]');
        if (scope.length===1 && scope[0].matches(landmarks) && scope[0].localName!==want.tag)
          return scope[0].getElementsByTagName(want.tag);
      }
    }
    return doc.getElementsByTagName(want.tag);
  }
  function resolve(want) {
    const doc=inFrame(want.frames), ev=want.evidence;
    const identified=want.id || want.label || want.heading || ev &&
      (ev.item || ev.link || ev.words || ev.attr || ev.column || ev.context || ev.landmark || ev.role || ev.top);
    if (!identified && !/^(?:table|ol|ul|main|nav|header|footer|aside)$/.test(want.tag)) refuse("no_evidence");
    let best;
    const nodes=candidates(doc,want);
    for (let i=0;i<nodes.length;++i) {
      budget();
      const e=nodes[i];
      if (e.localName!==want.tag || !eligible(e) || e.closest(excluded) || !visible(e)) continue;
      if (ev?.landmark && key(e.closest(landmarks))!==ev.landmark) continue;
      if (ev?.link && link(e.closest("a[href]"))!==ev.link) continue;
      if (ev?.item && itemKey(item(e))!==ev.item) continue;
      if (ev?.words && words(readText(e,256))!==ev.words) continue;
      const a=describe(e,want.frames,ev?.top);
      if (want.id && a.id!==want.id || want.label && a.label!==want.label) continue;
      if (ev) {
        const actual=a.evidence;
        if (["item","link","words","attr","role","column","landmark","context"].some(k=>ev[k] && actual[k]!==ev[k])) continue;
        if (!ev.item && want.heading && a.heading!==want.heading) continue;
        if (!want.id && !want.label && !ev.words && !ev.link && !ev.item && !ev.attr &&
            !ev.column && !ev.top && want.path!==a.path && !e.matches(lists)) refuse("ambiguous");
      } else {
        // Pre-evidence recordings require the original corroboration.
        if (want.heading && a.heading!==want.heading || !want.heading && !want.label ||
            !want.id && (!want.heading || !want.label) && want.path!==a.path) continue;
      }
      // Never use position to settle two plausible identities.
      if (best) refuse("ambiguous");
      best=e;
    }
    budget();
    if (!best) refuse("item_gone");
    if (ev && !ev.item && !ev.words && !ev.link && !ev.top && !best.matches(lists) && path(best)!==want.path) {
      // A moved stand-alone metric cannot displace another at the old location.
      let prior=doc.body;
      for (const part of want.path.split("/")) {
        const [tag,index]=part.split(".");
        prior=prior?.children[Number(index)];
        if (prior?.localName!==tag) { prior=null; break; }
      }
      if (prior && prior!==best && visible(prior)) refuse("ambiguous");
    }
    return best;
  }

  function rect(e) {
    let {x,y,width,height}=e.getBoundingClientRect();
    for (const f of chain(e).reverse()) {
      x+=f.getBoundingClientRect().x+f.clientLeft;
      y+=f.getBoundingClientRect().y+f.clientTop;
    }
    return {x,y,left:x,top:y,bottom:y+height,width,height};
  }

  function inspect(e,x,y,width,height,masks) {
    const doc=e.ownerDocument, w=doc.defaultView;
    if (x<0 || y<0 || x+width>w.innerWidth || y+height>w.innerHeight || w.visualViewport?.scale!==1) refuse("unreachable");
    for (const field of doc.querySelectorAll(controls+",iframe,frame")) {
      budget();
      if (field===e || !visible(field)) continue;
      const r=field.getBoundingClientRect();
      if (r.x<x+width && r.y<y+height && r.x+r.width>x && r.y+r.height>y) {
        masks.push({x:r.x-x,y:r.y-y,width:r.width,height:r.height});
      }
    }
    for (const u of [0.1,0.5,0.9]) for (const v of [0.1,0.5,0.9]) {
      const front=doc.elementFromPoint(x+u*width,y+v*height);
      if (!front || !e.contains(front)) refuse("covered");
    }
    if (doc===document) return {x,y,width,height,viewport:innerWidth,scroll_x:scrollX,scroll_y:scrollY};
    const frame=w.frameElement;
    const r=frame.getBoundingClientRect();
    if (Math.abs(frame.offsetWidth-r.width)>1 || Math.abs(frame.offsetHeight-r.height)>1) refuse("frame");
    return inspect(frame,x+r.x+frame.clientLeft,y+r.y+frame.clientTop,width,height,masks);
  }

  function listRows(e,top) {
    const rows=[], elements=[];
    let hasData=false, size=0;
    for (const row of e.matches("table") ? e.rows : e.children) {
      budget();
      if (!visible(row) || row.matches(excluded)) continue;
      let cells;
      if (row.cells) {
        if (top && !row.querySelector("td")) continue;
        cells=[];
        for (const c of row.cells) {
          if (!visible(c) || c.matches(excluded)) continue;
          if (c.matches("td")) hasData=true;
          if (cells.length===32) refuse("too_large");
          cells.push(readText(c,2048));
        }
      } else {
        cells=[readText(row,2048)];
        hasData=true;
      }
      if (!cells.some(Boolean)) continue;
      rows.push(cells);
      elements.push(row);
      size+=bytes(JSON.stringify(cells));
      if (rows.length>100 || size>8192 || cells.some(s=>bytes(s)>2048)) refuse("too_large");
      if (top && rows.length===top) break;
    }
    if (!hasData || !rows.length) refuse("no_data");
    if (top && rows.length<top) refuse("item_gone");
    return {rows,elements};
  }
  function content(e,top) {
    if (!visible(e)) refuse("invisible");
    if (e.closest(excluded)) refuse("field");
    if (e.closest('[aria-busy=true],[role=progressbar]')) refuse("loading");
    const {rows,elements}=e.matches(lists) || top ? listRows(e,top) : {rows:[],elements:[]};
    for (const node of top ? elements : [e]) {
      for (const busy of node.querySelectorAll('[aria-busy=true],[role=progressbar]')) {
        budget();
        if (visible(busy)) refuse("loading");
      }
    }
    const text=rows.length ? clean(rows.flat().join(" ")) : readText(e) || short(e.getAttribute("alt")) || short(e.getAttribute("aria-label"));
    if (!text) refuse("empty");
    if (/^(?:[-.\s]+|no (?:results|items|data).*|empty|n\/a)$/i.test(text)) refuse("no_data");
    if (/^(?:loading[. \u2026]*|please wait[. \u2026]*)$/i.test(text)) refuse("loading");
    if (/^(?:error|access denied|forbidden|not found)$/i.test(text)) refuse("page_error");
    if (bytes(text)>8192 || bytes(JSON.stringify(rows))>8192) refuse("too_large");
    return {text,rows,elements};
  }

  let serial=0,last;
  function restore() {
    const state=last;
    last=null;
    if (!state) return;
    clearTimeout(state.timer);
    for (const [w,x,y] of state.scroll) {
      if (w.scrollX!==x || w.scrollY!==y) w.scrollTo({left:x,top:y,behavior:"instant"});
    }
  }
  function capture(index,check=false) {
    const {e,anchor,parents,token}=last;
    if (!e.isConnected) refuse("changed");
    const frames=chain(e);
    for (const f of frames) health(f.contentDocument);
    const top=anchor.evidence?.top || 0;
    const {text,rows,elements}=content(e,top);
    if (JSON.stringify(describe(e,frames.map(frameKey),top))!==JSON.stringify(anchor)) refuse("changed");
    const bounds=()=>{
      if (!top) return e.getBoundingClientRect();
      const boxes=elements.map(n=>n.getBoundingClientRect());
      const x=Math.min(...boxes.map(r=>r.x)),y=Math.min(...boxes.map(r=>r.y));
      return {x,y,width:Math.max(...boxes.map(r=>r.x+r.width))-x,height:Math.max(...boxes.map(r=>r.y+r.height))-y};
    };
    const w=e.ownerDocument.defaultView;
    const box=bounds();
    if (box.width<1 || box.height<1) refuse("invisible");
    const count=(size,viewport)=>size<=viewport ? 1 : Math.ceil(size/(0.75*viewport));
    const cols=count(box.width,w.innerWidth), rowsCount=count(box.height,w.innerHeight);
    if (cols*rowsCount>32) refuse("picture_limit");
    if (index>=cols*rowsCount) refuse("changed");
    const tile={col:index%cols,row:Math.floor(index/cols),cols,rows:rowsCount};
    const width=box.width/cols, height=box.height/rowsCount;
    const place=()=>{
      const b=bounds();
      return {x:b.x+tile.col*width,y:b.y+tile.row*height};
    };
    let {x,y}=place();
    if (!check && (x<0 || y<0 || x+width>w.innerWidth || y+height>w.innerHeight || frames.some(f=>{
      const r=rect(f);
      return r.x<0 || r.y<0 || r.x+r.width>innerWidth || r.y+r.height>innerHeight;
    }))) {
      (elements[0] || e).scrollIntoView({block:"center",inline:"center",behavior:"instant"});
      const p=place();
      w.scrollBy({left:p.x+(width-w.innerWidth)/2,top:p.y+(height-w.innerHeight)/2,behavior:"instant"});
      ({x,y}=place());
    }
    if (index && (last.width!==box.width || last.height!==box.height)) refuse("changed");
    if (last.index!==undefined && resolve(anchor)!==e) refuse("changed");
    last.width=box.width;
    last.height=box.height;
    const masks=[];
    const rectData=inspect(e,x,y,width,height,masks);
    last.index=index;
    return {state:"found",region:{anchor,parents,text,rows,token,tile,masks,rect:rectData}};
  }
  function found(e,parents=0,top=0) {
    if (!eligible(e) || !visible(e)) refuse("invisible");
    if (e.closest(excluded)) refuse("field");
    if (e.closest('[aria-busy=true],[role=progressbar]')) refuse("loading");
    if (!top && !e.matches(lists) && !readText(e,32) && !short(e.getAttribute("alt")) &&
        !short(e.getAttribute("aria-label"))) refuse("empty");
    const frames=chain(e);
    const anchor=describe(e,frames.map(frameKey),top);
    if (bytes(JSON.stringify(anchor))>1900) refuse("too_large");
    if (resolve(anchor)!==e) refuse("ambiguous");
    const scroll=[document,...frames.map(f=>f.contentDocument)].map(d=>{
      const w=d.defaultView;
      return [w,w.scrollX,w.scrollY];
    });
    last={e,anchor,parents,token:++serial,scroll,timer:setTimeout(restore,30000)};
    return capture(0);
  }
  function point(e,follow) {
    if (!e) refuse("picker_closed");
    if (e.matches("iframe,frame")) refuse("frame");
    let parents=0;
    if (e.matches('input[type=checkbox],input[type=radio]') && eligible(e.parentElement)) {
      e=e.parentElement;
      ++parents;
    }
    if (e.closest(controls)) refuse("field");
    const top=follow?.top ?? 0;
    if (follow && typeof follow==="object" && (!Number.isInteger(top) || top<1 || top>100)) refuse("invalid_request");
    if (top) {
      const list=e.closest(lists) || item(e)?.parentElement;
      if (!list || !eligible(list)) refuse("no_evidence");
      while (e!==list) { e=e.parentElement; ++parents; }
      return found(e,parents,top);
    }
    if (follow==="item" && e.matches(lists)) {
      const first=listRows(e,1).elements[0];
      return found(first);
    }
    let why="no_evidence";
    for (;eligible(e) && parents<=8; e=e.parentElement,++parents) {
      if (parents && e.matches(lists) && follow==="item") break;
      try { return found(e,parents); }
      catch (err) {
        restore();
        if (!["ambiguous","no_evidence","empty","invisible","covered","item_gone"].includes(err?.why)) throw err;
        why=err.why;
      }
    }
    refuse(why);
  }

  let recording, owner, events=[], picker, picked;
  function record(session) {
    if (!session || recording && owner!==session) return stale("recording_ended");
    if (recording) return ready;
    owner=session;
    const chosen=location.href;
    const abort=recording=new AbortController();
    const options={signal:abort.signal,capture:true};
    const push=event=>{if(events.length<=32) events.push(event);};
    const input=event=>{
      if (location.href!==chosen) return abort.abort();
      if (event.isTrusted && events.at(-1)?.kind!=="input") push({kind:"input"});
    };
    document.addEventListener("input",input,options);
    // Entries in same-origin subdocuments are always handed back to the person.
    let budget=64;
    function observeFrames(doc,depth) {
      if (!depth) return;
      for (const frame of doc.querySelectorAll("iframe,frame")) {
        if (--budget<0) return;
        const child=frame.contentDocument;
        if (!child || child.location.origin!==location.origin) continue;
        child.addEventListener("input",input,options);
        observeFrames(child,depth-1);
      }
    }
    observeFrames(document,4);
    document.addEventListener("click",event=>{
      if (location.href!==chosen) return abort.abort();
      if (!event.isTrusted || picker) return;
      const e=event.target.closest('button,[role=button]');
      if (!e || e.closest(controls) || e.querySelector(controls)) return;
      if (e.closest("form")?.querySelector(controls)) {
        if (events.at(-1)?.kind!=="input") push({kind:"input"});
        return;
      }
      begin();
      try {
        const label=short(readText(e,120));
        if (label) push({kind:"button",anchor:describe(e,[]),label});
      } catch {
        push({kind:"input"});
      } finally { headingCache=null; }
    },options);
    const timer=setTimeout(()=>abort.abort(),600000);
    abort.signal.addEventListener("abort",()=>{clearTimeout(timer); recording=null; owner=null; events=[];});
    addEventListener("pagehide",()=>abort.abort(),{signal:abort.signal,once:true});
    return ready;
  }
  function close() { picker?.close(); picker=null; picked=null; }
  function pick() {
    close();
    const ui=picker=pickerKit.session([],e=>e.localName,true,{rect,eligible,hit,parent});
    if (!ui) return stale("picker_closed");
    const options={signal:ui.signal,capture:true};
    const timer=setTimeout(close,120000);
    ui.signal.addEventListener("abort",()=>clearTimeout(timer));
    addEventListener("pagehide",close,options);
    addEventListener("keydown",ev=>{
      if (!ev.isTrusted || !(ev.key==="Escape" || ui.key(ev))) return;
      ev.preventDefault(); ev.stopImmediatePropagation();
      if (ev.key==="Escape") close();
    },options);
    ui.cover.addEventListener("click",ev=>{
      if (!ev.isTrusted) return;
      ev.preventDefault(); ev.stopImmediatePropagation();
      const el=ui.target(ev);
      close(); picked=el;
    },options);
    ui.show();
    return ready;
  }
  function execute(request) {
    switch(request.op) {
      case "record": return record(request.session);
      case "drain":
        if (!recording || owner!==request.session) refuse("recording_ended");
        if (events.length>32) refuse("event_limit");
        return {state:"events",events:events.splice(0)};
      case "stop":
        if (owner!==request.session) refuse("recording_ended");
        recording.abort();
        return ready;
      case "pick": return pick();
      case "cancel": close(); return ready;
      case "restore":
        if (last?.token===request.token) restore();
        return ready;
      case "inspect":
      case "poll": if (picker) return {state:"pending"}; break;
    }
    health(document);
    if (request.op==="check" || request.op==="tile") {
      if (!last || request.token!==last.token) refuse("changed");
      return request.op==="check" ? capture(last.index,true) : capture(request.index);
    }
    restore();
    switch(request.op) {
      case "ready": return ready;
      case "inspect":
      case "keep": {
        if (!picked?.isConnected || !Number.isInteger(request.level) || request.level>8) refuse("picker_closed");
        let el=picked;
        for (let n=0;n<request.level;n++) {
          const up=el.parentElement;
          if (!eligible(up) || up.closest(excluded)) break;
          el=up;
        }
        const list=el.closest(lists);
        const count=list ? Math.min(100,list.children.length) : 0;
        const top=request.follow?.top;
        if (top && list) el=list;
        if (request.op==="keep") {
          picked=null;
          return point(el,request.follow);
        }
        if (!eligible(el) || !visible(el) || el.closest(excluded)) refuse("field");
        const r=rect(el);
        const x=Math.max(0,r.x), y=Math.max(0,r.y);
        const w=Math.min(innerWidth,r.x+r.width)-x,h=Math.min(innerHeight,r.y+r.height)-y;
        if (w<=0 || h<=0) refuse("invisible");
        return {state:"preview",at:[x/innerWidth,y/innerHeight,w/innerWidth,h/innerHeight],
          text:readText(el,160).slice(0,160),list:count || null};
      }
      case "poll": {
        const e=picked;
        picked=null;
        return point(e,request.follow);
      }
      case "point": return point(hit(document.elementFromPoint(request.x,request.y),request.x,request.y),request.follow);
      case "named": {
        const e=document.getElementById(request.id);
        if (!e) refuse("item_gone");
        if (!eligible(e) || short(e.id)!==request.id || e.closest(excluded)) refuse("invalid_target");
        if (document.querySelectorAll('[id="'+CSS.escape(request.id)+'"]').length!==1) refuse("ambiguous");
        const a=describe(e,[]);
        if (a.label!==request.quote && a.heading!==request.quote) refuse("changed");
        return found(e);
      }
      case "find": return found(resolve(request.anchor),0,request.anchor.evidence?.top);
      case "button": {
        const e=resolve(request.anchor);
        const all=document.querySelectorAll('button,[role=button],[role=menuitem],[role=tab]');
        if (all.length>256 || !e.matches(buttons) || e.matches(":disabled,[aria-disabled=true]") ||
            e.querySelector(excluded) || e.closest("form")?.querySelector(controls) ||
            short(readText(e,120))!==request.label || Array.from(all).some(b=>b!==e && visible(b) &&
              (short(readText(b,120))===request.label || short(b.getAttribute("aria-label"))===request.label))) refuse("button_changed");
        return found(e);
      }
      default: refuse("invalid_request");
    }
  }
  return ([url, request])=>{
    try {
      begin();
      if (location.href!==url) refuse("document_changed");
      const raw=JSON.stringify(execute(request));
      budget();
      if (bytes(raw)>24576) refuse("too_large");
      return raw;
    } catch (err) {
      if (last && (request.token===last.token || ["point","poll","keep","find","named","button"].includes(request.op))) restore();
      return JSON.stringify(err?.state==="stale" ? err : stale("invalid_request"));
    } finally { headingCache=null; positions=null; }
  };
})();
