// Small invented trees. The reference manual repeats identical syntax tokens,
// so the saved fixture stays small and its last section is beyond node 8,000.
export function stories(add, order=["east","west"]) {
  const table=add("table");
  for (const slug of order) {
    const row=add("tr",{}, "",table);
    add("td",{},"▲",row);
    const cell=add("td",{},"",row);
    add("a",{href:"/story/"+slug},"A new crossing",cell);
    add("span",{},slug==="east"?"21":"14",cell);
  }
  return table;
}

export function issues(add) {
  const list=add("ul",{"aria-label":"Tickets"});
  for (const name of ["paint","scroll"]) {
    const row=add("li",{"data-id":name},"",list);
    add("a",{href:"/issues/"+name},name,row);
    add("button",{},"Star",row);
    add("input",{type:"checkbox"},"",row);
    add("textarea",{},"private note",row);
    add("select",{},"private option",row);
    add("span",{contenteditable:"true"},"private text",row);
    add("script",{},"hidden script",row);
    add("iframe",{},"private frame",row);
  }
  return list;
}

export function article(add) {
  const main=add("main");
  add("h2",{},"Geography",main);
  for (let i=0;i<80;i++) add("p",{},"A paragraph about the river.",main);
  return add("p",{},"The old port lies west of the bridge.",main);
}

export function manual(add) {
  const main=add("main");
  for(let i=0;i<8100;i++) add("span",{},"fn",main);
  const section=add("section",{id:"capacity"},"",main);
  add("h3",{},"Capacity",section);
  return add("code",{"data-testid":"example"},"reserve(size)",section);
}

export function project(add) {
  add("a",{href:"/login"},"Sign in");
  add("div",{role:"alert"},"Error loading sidebar");
  add("div",{"aria-busy":"true"},"Loading");
  add("dialog",{role:"dialog",hidden:""},"Sign in");
  const card=add("section",{id:"project"});
  add("span",{},"Files",card);
  add("button",{},"Star",card);
  add("style",{},"private style",card);
  add("template",{},"private template",card);
  return card;
}

export function landing(add) {
  const nav=add("nav");
  const link=add("a",{href:"/learn"},"",nav);
  add("span",{},"Learn",link);
  return add("svg",{},"",link);
}
