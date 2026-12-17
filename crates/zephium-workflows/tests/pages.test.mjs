import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";
import * as fixtures from "./fixtures.mjs";

const source=readFileSync(new URL("../../zephium-engine/src/platform/workflow.js",import.meta.url),"utf8");

// Model just the DOM operations used by the private-world recipe.
function page(now=()=>0) {
  const events={};
  const location={origin:"https://farm.example",href:"https://farm.example/fruit",pathname:"/fruit"};
  const view={innerWidth:800,innerHeight:600,visualViewport:{scale:1},scrollX:0,scrollY:0,
    scrollTo({left,top}) { this.scrollX=left; this.scrollY=top; },
    scrollBy({left,top}) { this.scrollX+=left; this.scrollY+=top; },
    performance:{getEntriesByType:()=>[{responseStatus:200}]}};
  const doc={title:"Harvest",readyState:"complete",defaultView:view,location,nodes:[],
    elementFromPoint:()=>doc.front,
    addEventListener:(name,fn)=>{events[name]=fn;},
    querySelectorAll:s=>doc.nodes.filter(e=>e.matches(s)),
    getElementsByTagName:t=>doc.nodes.filter(e=>e.localName===t),
    createTreeWalker(root,_,filter) {
      function* walk(e) {
        if (e.text) {
          const n={nodeType:3,parentElement:e,substringData:(i,len)=>e.text.slice(i,i+len)};
          if (filter.acceptNode(n)===1) yield n;
        }
        for(const c of e.children) if(filter.acceptNode(c)!==2) yield* walk(c);
      }
      const it=walk(root);
      return {nextNode:()=>it.next().value};
    }
  };
  function add(tag,attrs={},text="",parent=doc.body) {
    const e={nodeType:1,id:attrs.id||"",localName:tag,ownerDocument:doc,isConnected:true,
      parentElement:parent,children:[],text,attrs,
      getAttribute:k=>attrs[k]??null,
      closest(s){return this.matches(s)?this:parent?.closest(s)??null;},
      matches(s){return s.split(",").some(part=>{
        const m=/^([\w-]*)(?:\[([\w-]+)(?:="?([^"\]]+)"?)?\])?/.exec(part);
        return (m[1]===tag||!m[1]&&m[2]) && (!m[2] || m[2] in attrs && (!m[3]||attrs[m[2]]===m[3]));
      });},
      querySelectorAll:s=>doc.nodes.filter(n=>n!==e && e.contains(n) && n.matches(s)),
      querySelector(s){return this.querySelectorAll(s)[0]??null;},
      getElementsByTagName(t){return this.querySelectorAll(t);},
      contains(n){return n===this || !!n?.parentElement && this.contains(n.parentElement);},
      compareDocumentPosition:n=>doc.nodes.indexOf(n)>doc.nodes.indexOf(e)?4:2,
      getClientRects:()=>[{}],checkVisibility:()=>!("hidden" in attrs),scrollIntoView:()=>{},
      getBoundingClientRect:()=>({x:2,y:4,width:80,height:20})};
    if(tag==="table") e.rows=e.children;
    if(tag==="tr") e.cells=e.children;
    if(tag==="td"||tag==="th") e.cellIndex=parent.children.length;
    if (parent) {
      e.previousElementSibling=parent.children.at(-1);
      if (e.previousElementSibling) e.previousElementSibling.nextElementSibling=e;
      parent.children.push(e);
    }
    doc.nodes.push(e);
    return e;
  }
  doc.body=add("body");
  const recipe=runInNewContext(source+"\nworkflowRecipe",{
    document:doc,location,innerWidth:800,innerHeight:600,scrollX:0,scrollY:0,AbortController,
    CSS:{escape:s=>s},performance:{now},TextEncoder,URL,
    setTimeout:()=>0,clearTimeout:()=>{},addEventListener:()=>{}
  });
  const read=request=>JSON.parse(recipe([location.href,request]));
  const item=(id,label,amount="18",tag="div")=>add(tag,{id,"aria-label":label},amount);
  function point(e,follow){doc.front=e;return read({op:"point",x:5,y:5,follow});}
  return {doc,add,item,events,read,point};
}

test("a changed price can move, but its label and identity must agree",()=>{
  const first=page();
  const {region:{anchor}}=first.point(first.item("price","Pears"));
  const next=page();
  next.add("h3",{},"Harvest");
  next.doc.front=next.item("price","Pears","22");
  const refresh=()=>next.read({op:"find",anchor});
  assert.equal(refresh().region.text,"22");
  const collision=page();
  collision.item("other","Plums","12");
  collision.doc.front=collision.item("price","Pears","22");
  assert.equal(collision.read({op:"find",anchor}).why,"ambiguous");
  next.doc.front.attrs["aria-label"]="Plums";
  assert.equal(refresh().why,"item_gone");
  next.doc.front.attrs["aria-label"]="Pears";
  next.item("price","Pears","37");
  assert.equal(refresh().why,"ambiguous");
});

test("walls, loading, empty lists and fields are never readings",()=>{
  const {doc,item,read,add}=page();
  const point=()=>read({op:"point",x:5,y:5});
  doc.front=item("price","Pears");
  for (const title of ["Sign in","Error","Checking your browser","Are you a robot?","No results"]) {
    doc.title=title;
    assert.ok(point().why);
  }
  doc.title="Harvest";doc.readyState="interactive";
  assert.equal(point().why,"not_ready");
  doc.readyState="complete";
  doc.front=item("basket","Basket","No items","ul");
  assert.equal(point().why,"no_data");
  doc.front=add("input",{type:"password"});
  assert.equal(point().why,"field");
  doc.front=add("div",{"aria-busy":"true"},"old price");
  assert.equal(point().why,"loading");
  doc.defaultView.performance.getEntriesByType=()=>[{responseStatus:503}];
  assert.equal(point().why,"http_error");
  let time=0;
  const slow=page(()=>time+=110);
  assert.equal(slow.point(slow.item("price","Pears")).why,"time_limit");
});
test("input is a request to the person, even when a personal field looks ordinary",()=>{
  const {events,read}=page();
  assert.equal(read({op:"record",session:"chosen"}).state,"ready");
  for (const op of ["record","drain","stop"]) {
    assert.equal(read({op,session:"different"}).state,"stale");
  }
  let accesses=0;
  for (const autocomplete of ["current-password","cc-number","one-time-code","email","name","off"]) {
    const target={autocomplete,get value(){++accesses;return "must never be read"}};
    events.input({target,isTrusted:false});
    assert.deepEqual(read({op:"drain",session:"chosen"}).events,[]);
    events.input({target,isTrusted:true});
    events.input({target,isTrusted:true});
    assert.deepEqual(read({op:"drain",session:"chosen"}).events,[{kind:"input"}]);
  }
  assert.equal(accesses,0);
  assert.equal(read({op:"stop",session:"chosen"}).state,"ready");
});

test("the crop includes frame offsets and borders, and refuses a different frame",()=>{
  const outer=page(), inner=page();
  const frame=outer.doc.front=outer.item("stats","","","iframe");
  Object.assign(frame,{contentDocument:inner.doc,clientLeft:1,clientTop:2,offsetWidth:260,offsetHeight:180,
    getBoundingClientRect:()=>({x:12,y:14,left:12,top:14,width:260,height:180})});
  inner.doc.defaultView.frameElement=frame;
  inner.doc.front=inner.item("pears","Pears");
  const {region}=outer.read({op:"point",x:40,y:25});
  assert.equal(region.rect.x,15);
  assert.equal(region.rect.y,20);
  assert.equal(outer.read({op:"find",anchor:region.anchor}).state,"found");
  inner.doc.location.href+="/plums";
  assert.equal(outer.read({op:"find",anchor:region.anchor}).state,"stale");
  frame.contentDocument=null;
  assert.equal(outer.read({op:"point",x:40,y:25}).state,"stale");
});

test("an approved button must still be the only control with its name",()=>{
  const {doc,item,read,events}=page();
  doc.front=item("send","Send","Send","button");
  read({op:"record",session:"chosen"});
  events.click({isTrusted:true,target:{closest:()=>doc.front}});
  const [event]=read({op:"drain",session:"chosen"}).events;
  const check=()=>read({op:"button",anchor:event.anchor,label:event.label});
  assert.equal(check().state,"found");
  item("another","Send","Send","button");
  assert.equal(check().state,"stale");
});

test("a story follows its link across reordering, a top selection follows rank",()=>{
  const a=page(), rows=fixtures.stories(a.add).rows;
  const {region:{anchor}}=a.point(rows[0].cells[1].children[1]);
  const top=a.point(rows[0],{top:1}).region.anchor;
  const b=page(), reordered=fixtures.stories(b.add,["west","east"]).rows;
  b.doc.front=reordered[1].cells[1].children[1];
  b.doc.front.text="29";
  assert.equal(b.read({op:"find",anchor}).region.text,"29");
  b.doc.front=reordered[0];
  assert.match(b.read({op:"find",anchor:top}).region.text,/14/);
  const gone=page();
  gone.doc.front=fixtures.stories(gone.add,["west"]).rows[0];
  assert.equal(gone.read({op:"find",anchor}).why,"item_gone");
  const tie=page();
  tie.doc.front=fixtures.stories(tie.add,["east","east"]).rows[0];
  assert.equal(tie.read({op:"find",anchor}).why,"ambiguous");

  const plain=page(),list=plain.add("ul");
  const row=plain.add("li",{},"",list);
  plain.add("span",{},"Pears",row);
  const number=plain.add("strong",{},"8",row);
  const saved=plain.point(number).region.anchor;
  number.text="11";
  assert.equal(plain.read({op:"find",anchor:saved}).region.text,"11");
  row.children[0].text="Apples";
  assert.equal(plain.read({op:"find",anchor:saved}).why,"item_gone");
});

test("controls and frames are masked and skipped in list text and its rows",()=>{
  const {point,add}=page();
  const list=fixtures.issues(add);
  const {region}=point(list);
  assert.deepEqual(region.rows,[["paint Star"],["scroll Star"]]);
  assert.equal(region.masks.length,10);
  assert.doesNotMatch(JSON.stringify(region),/private|hidden script/);
  assert.equal(point(list.children[0]).region.text,"paint Star");
});

test("healthy project, distant heading, large manual and an icon's nearest link survive reload",()=>{
  for(const name of ["project","article","manual","landing"]) {
    const a=page(), b=page();
    const result=a.point(fixtures[name](a.add));
    assert.equal(result.state,"found",name+" "+result.why);
    const {anchor,text,parents}=result.region;
    if(name==="article") assert.equal(anchor.heading,"Geography");
    if(name==="landing") {assert.equal(parents,1);assert.equal(anchor.tag,"a");}
    if(name==="project") assert.equal(text,"Files Star");
    b.doc.front=fixtures[name](b.add);
    assert.equal(b.read({op:"find",anchor}).region.text,text);
  }
});

test("partly off-screen and oversized crops cover both axes and restore scroll",()=>{
  const {point,read,item,doc}=page();
  const w=doc.defaultView;
  const box=item("chart","Sales");
  box.getBoundingClientRect=()=>({x:-10-w.scrollX,y:520-w.scrollY,width:1200,height:900});
  const {region}=point(box);
  assert.deepEqual(region.tile,{col:0,row:0,cols:2,rows:2});
  const token=region.token;
  for(let index=0;index<4;++index) {
    const tile=read({op:"tile",index,token}).region;
    assert.deepEqual(read({op:"check",token}).region,tile);
    assert.equal(tile.rect.width,600);
    assert.equal(tile.rect.height,450);
  }
  read({op:"restore",token});
  assert.equal(w.scrollY,0);
  assert.equal(read({op:"check",token}).why,"changed");
});

test("a value follows both headers after its row and column move",()=>{
  function reading(names,metrics) {
    const {add,point,doc,read}=page();
    const table=add("table");
    const header=add("tr",{},"",table);
    for(const text of ["Place",...metrics]) add("th",{},text,header);
    let price;
    for(const name of names) {
      const row=add("tr",{},"",table);
      add("th",{},name,row);
      for(const metric of metrics) {
        const value=add("td",{},String(doc.nodes.length),row);
        if (name==="East" && metric==="Price") price=value;
      }
    }
    doc.front=price;
    return {read,price,point};
  }
  const a=reading(["East","West"],["Price","Stock"]);
  const {region:{anchor}}=a.point(a.price);
  const b=reading(["West","East"],["Stock","Price"]);
  b.price.text="41";
  assert.equal(b.read({op:"find",anchor}).region.text,"41");
  const gone=reading(["East"],["Stock"]);
  assert.equal(gone.read({op:"find",anchor}).why,"item_gone");
});
