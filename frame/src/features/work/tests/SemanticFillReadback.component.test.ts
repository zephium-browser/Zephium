import { expect, inject, test } from "vitest";

test.each(["invoke", "prepareCdpAction"] as const)(
  "%s checks the final native value and hints an unnamed button",
  async (entry) => {
    const frame = document.createElement("iframe");
    frame.width = "800";
    frame.height = "400";
    frame.srcdoc = `<input aria-label="City"><button><svg width="16" height="16"><use href="#download-file"></use></svg></button><button aria-description="Refresh results"></button><table><tr><th>June invoice</th><td><button></button></td></tr></table><script>${inject("semanticMediaRuntime")}
      addEventListener("load", async () => {
        try {
          const api = globalThis.__zephiumSemanticRuntimeV1;
          const input = document.querySelector("input");
          const results = [];
          for (let i = 1; i <= 3; i++) {
            if (i === 2) input.maxLength = 2;
            if (i === 3) {
              input.removeAttribute("maxlength");
              input.addEventListener("change", () => queueMicrotask(() => { input.value = input.value.toUpperCase(); }));
            }
            const snapshot = JSON.parse(api.invoke(JSON.stringify({v:1,i,g:i,s:{k:"initial"},b:{n:128,t:16384,w:65536,x:4096,geo:true}})));
            const n = snapshot.n.find(n => n.r === "textbox");
            const f = {...(n.ak === undefined ? {} : {a:n.ak}),r:8,o:n.o||0,q:n.q==="sensitive"?2:1,s:n.s||0,n:n.n??null,vk:n.v?.k==="text"?1:0,vt:n.v?.value??null,vo:0,vb:false};
            const fill = await api["${entry}"](JSON.stringify({v:1,o:"action_execute",a:i,i,g:i,t:n.k,r:n.r,k:"fill",q:1000,e:n.b,p:0,z:i===1?"Lima":"Oslo",f,of:null}));
            results.push([fill,input.value,...snapshot.n.filter(n => n.r === "button").map(n => n.n)]);
          }
          document.documentElement.dataset.result = JSON.stringify(results);
        } catch (e) { document.documentElement.dataset.result = String(e); }
      });</script>`;
    document.body.append(frame);
    try {
      const result = () => frame.contentDocument?.documentElement.dataset.result;
      await expect.poll(result).toBeTruthy();
      const rows = JSON.parse(result()!) as [string[], string[], string[]];
      expect(rows[0][0]).toMatch(/^\{/);
      expect(rows[0].slice(1)).toEqual([
        "Lima",
        "download file",
        "Refresh results",
        "June invoice",
      ]);
      expect(rows[1].slice(0, 2)).toEqual(["E2:fill_value_mismatch", "Os"]);
      expect(rows[2].slice(0, 2)).toEqual(["E2:fill_value_mismatch", "OSLO"]);
    } finally {
      frame.remove();
    }
  },
);
