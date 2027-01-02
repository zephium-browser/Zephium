//! Mechanical pins for the Ask panel's Browse reader: the document-start
//! piece stays small and closed, Rust is the only source of program bytes,
//! nothing evaluates script through an activation-granting API, recipes are
//! closed invocations, and the reader never reaches private windows.

use std::path::Path;

const BOOTSTRAP: &str = "crates/zephium-engine/src/platform/page_reader_bootstrap.js";
const WORKFLOW: &str = "crates/zephium-engine/src/platform/workflow.js";
const ENGINE: &str = "crates/zephium-engine/src/lib.rs";
const CARDS: &str = "crates/zephium-host/src/cards.rs";
const NETWORK: &str = "crates/zephium-engine/src/network.rs";
const PROFILES: &str = "crates/zephium-engine/src/host/profiles.rs";
const LIFECYCLE: &str = "crates/zephium-engine/src/host/lifecycle.rs";
const RECIPES: &str = "crates/zephium-engine/src/platform/page_reader_recipes.js";
const KIT: &str = "crates/zephium-engine/src/host/picker_kit.js";
const SERVE: &str = "crates/zephium-engine/src/platform/macos/page_reader_serve.js";
const RECIPE: &str = "crates/zephium-engine/src/platform/page_recipe.rs";
const MACOS_READER: &str = "crates/zephium-engine/src/platform/macos/browse_reader.rs";
const WINDOWS_READER: &str = "crates/zephium-engine/src/platform/windows/browse_reader.rs";
const PROTOCOL: &str = "crates/zephium-engine/src/platform/agent_semantic_cdp_protocol.rs";
const HOST: &str = "crates/zephium-engine/src/host/page_reader.rs";
const WORKFLOW_HOST: &str = "crates/zephium-engine/src/host/workflow.rs";
const SURFACE_MANIFEST: &str = "crates/zephium-page-surface/Cargo.toml";
const SHELL_MANIFEST: &str = "crates/zephium-shell/Cargo.toml";
const CONSTRUCTION: &str = "crates/zephium-engine/src/host/construction.rs";
const PUBLIC: &str = "crates/zephium-engine/src/page_reader.rs";
const RUNTIME: &str = "crates/zephium-engine/src/platform/macos/semantic_runtime.rs";
const ENGINE_MANIFEST: &str = "crates/zephium-engine/Cargo.toml";
const PERSON: &str = "crates/zephium-agentic/src/semantic_person.rs";
const EFFECT: &str = "crates/zephium-agentic/src/agent_policy/effect.rs";
/// The only places a person-directed step may be prepared.
const PERSON_USERS: [&str; 1] = ["crates/zephium-engine/src/page_reader.rs"];
const SHIPPING_MANIFESTS: [&str; 2] = [
    "crates/zephium-host/Cargo.toml",
    "crates/zephium-product/Cargo.toml",
];
const MAX_BOOTSTRAP_BYTES: usize = 1_024;

const NATIVE_HEADER: [&str; 4] = [
    "#![deny(unsafe_op_in_unsafe_fn)]",
    "#![deny(clippy::undocumented_unsafe_blocks)]",
    "#![deny(clippy::dbg_macro,clippy::print_stderr,clippy::print_stdout)]",
    "#![cfg_attr(not(test),deny(clippy::panic,clippy::unreachable,clippy::unwrap_used))]",
];

/// Ways to run script that would confer user activation, or to run it in
/// the page's own world.
const EVALUATION: [&str; 8] = [
    "evaluateJavaScript",
    "callAsyncJavaScript",
    "evaluate_script",
    "ExecuteScript",
    "pageWorld",
    "defaultClientWorld",
    "\"userGesture\":true",
    "with_ipc_handler",
];

/// What the in-page pieces may never do: run strings, reach the network,
/// write markup, move the person, or act for them.
const PAGE_FORBIDDEN: [&str; 22] = [
    "eval(",
    "new Function",
    "fetch(",
    "XMLHttpRequest",
    "WebSocket",
    "sendBeacon",
    "import(",
    "innerHTML",
    "outerHTML",
    "insertAdjacentHTML",
    "document.write",
    "createElement",
    "setAttribute",
    "location.",
    "window.open",
    ".click(",
    "dispatchEvent",
    ".focus(",
    ".submit(",
    "localStorage",
    "indexedDB",
    "cookie",
];

pub(crate) fn check(repository: &Path) -> Result<(), String> {
    check_bootstrap(&read(repository, BOOTSTRAP)?)?;
    check_workflow(&read(repository, WORKFLOW)?)?;
    check_recipes(&read(repository, RECIPES)?)?;
    check_kit(&read(repository, KIT)?)?;
    check_serve(&read(repository, SERVE)?)?;
    check_recipe_grammar(&read(repository, RECIPE)?)?;
    check_macos_reader(&read(repository, MACOS_READER)?)?;
    check_windows_reader(
        &read(repository, WINDOWS_READER)?,
        &read(repository, PROTOCOL)?,
    )?;
    check_host(
        &read(repository, HOST)?,
        &read(repository, CONSTRUCTION)?,
        &read(repository, ENGINE)?,
    )?;
    for path in [CARDS, NETWORK, PROFILES, LIFECYCLE, ENGINE] {
        check_registration(path, &read(repository, path)?)?;
    }
    check_fixture(
        &read(repository, WORKFLOW_HOST)?,
        &read(repository, HOST)?,
        &read(repository, ENGINE_MANIFEST)?,
        &read(repository, SURFACE_MANIFEST)?,
        &read(repository, SHELL_MANIFEST)?,
    )?;
    check_public(&read(repository, PUBLIC)?)?;
    check_runtime_recipe(&read(repository, RUNTIME)?)?;
    check_probe_gate(&read(repository, ENGINE_MANIFEST)?)?;
    check_person_seam(
        &read(repository, PERSON)?,
        &read(repository, EFFECT)?,
        repository,
    )?;
    for manifest in SHIPPING_MANIFESTS {
        let manifest_text = read(repository, manifest)?;
        if manifest_text.contains("page-reader-probe") {
            return Err(format!("{manifest} reaches the page reader probe"));
        }
        if manifest_text.contains("check-app") {
            return Err(format!("{manifest} reaches the app check's fixture"));
        }
    }
    Ok(())
}

fn check_bootstrap(source: &str) -> Result<(), String> {
    if source.len() > MAX_BOOTSTRAP_BYTES || !source.is_ascii() {
        return Err(format!(
            "the document-start piece grew past {MAX_BOOTSTRAP_BYTES} bytes or left ASCII"
        ));
    }
    let compact = compact(source);
    for required in [
        "messageHandlers.zephiumPageAssistBootV1",
        "run=Function",
        "serve=run(a.slice(i+1))()",
        "[serve===null?\"B1\":\"B2:\"+token]",
        "if(r===\"Y1\")pull();",
        "a===\"S1\"",
        "a!==\"G1\"",
    ] {
        if compact.matches(required).count() != 1 {
            return Err(format!("the document-start piece lost {required}"));
        }
    }
    // The only program it runs is the reply to its own pull, on its own
    // private-world handler: never page text, never a second source.
    if compact.matches("run(").count() != 1 || compact.matches("Function").count() != 1 {
        return Err("the document-start piece runs a second source".to_owned());
    }
    for forbidden in PAGE_FORBIDDEN
        .iter()
        .chain(["document", "setTimeout", "setInterval"].iter())
    {
        if source.contains(forbidden) {
            return Err(format!("the document-start piece acquired {forbidden}"));
        }
    }
    Ok(())
}

fn check_workflow(source: &str) -> Result<(), String> {
    let compact = compact(source);
    for required in [
        r#"if(location.href!==url)refuse("document_changed");"#,
        r#"if(bytes(raw)>24576)refuse("too_large");"#,
        r#"default:refuse("invalid_request");"#,
        "if(!event.isTrusted||picker)return;",
        "if(!ev.isTrusted)return;",
        "if(!root||root.closest(excluded))return",
    ] {
        if !compact.contains(required) {
            return Err(format!("the workflow reader lost {required}"));
        }
    }
    // Unlike the other recipes this reads location and records interactions.
    // Review any change to the whole script before it enters either world.
    use sha2::{Digest, Sha256};
    if format!("{:x}", Sha256::digest(source))
        != "41a28a0858fbcf5f48dd4eaa2f76fb492f191e42651be462096d96d5fde5c3d0"
    {
        return Err("review workflow.js for page actions, navigation, field reads and recording before updating its digest".to_owned());
    }
    Ok(())
}

fn check_recipes(source: &str) -> Result<(), String> {
    let compact = compact(source);
    for required in [
        "constNAME=\"__zephiumPageAssistV1\";if(Object.hasOwn(globalThis,NAME))return;",
        "writable:false,configurable:false,enumerable:false",
        r#"if(encoded.startsWith("Q1:workflow:"))returnworkflowRecipe(parse(encoded.slice(12)));"#,
        "if(encoded===\"Q1:selection\")returnselection();",
        "if(encoded===\"Q1:spot\")returnspot();",
        "if(protectedField(active)||active.selectionEnd>active.selectionStart)return\"N\";",
        "if(encoded===\"Q1:outline\")returnoutline();",
        "encoded.startsWith(\"Q1:mark:\"))returnmarkQuote(encoded.slice(8));",
        "if(encoded===\"Q1:markplace\")returnmarkPlace();",
        // Of where a mark stands only numbers are said.
        "return\"A:\"+stringify([innerWidth,innerHeight,box.left,box.top,box.right,box.bottom].map((n)=>Math.max(0,Math.round(n))));",
        "try{quote=parse(encoded);}",
        "if(protectedField(active))return\"N\";",
        "MAX_NODES=48",
    ] {
        if !compact.contains(required) {
            return Err(format!("the recipes lost {required}"));
        }
    }
    if !compact.contains("consttouch=(event)=>{if(event.isTrusted)touched=true;};") {
        return Err("the recipes count something other than the person's own input".to_owned());
    }
    // Marks and picks: the person's own trusted input only, never passed
    // on to the page, and drawn only through the shared picker's layer.
    for required in [
        "if(!event.isTrusted||picking!==current)return;event.preventDefault();event.stopImmediatePropagation();",
        "constmade=kit.layer(LAYER_STYLE);",
        "ui=kit.session(PICK_BAR,contentLabel,reduced);",
        "if(SKIP.has(node.tagName)||node.tagName===\"OPTION\"",
        "if(typeofentry.h===\"string\"&&element.href!==entry.h)continue;",
    ] {
        if !compact.contains(required) {
            return Err(format!("the recipes lost {required}"));
        }
    }
    // Quotes marked together, what is under the hand while a person speaks,
    // and our own ring around one thing.
    for required in [
        r#"if(encoded.startsWith("Q1:quotes:"))returnmarkQuotes(encoded.slice(10));"#,
        r#"if(encoded.startsWith("Q1:under:"))returnunder(encoded.slice(9));"#,
        r#"if(encoded.startsWith("Q1:ring:"))returnring(encoded.slice(8));"#,
        r#"if(encoded.startsWith("Q1:unring:"))returnunring(Number(encoded.slice(10)));"#,
        r#"if(!Array.isArray(quotes)||quotes.length>3||quotes.some((quote)=>typeofquote!=="string"||quote.length>MAX_QUOTE))return"E";"#,
        // Of the quotes only their places in the list are said.
        r#"if(range){ranges.push(range);found.push(at+1);}"#,
        r#"return"M:"+found.join(",");"#,
        r#"if(!request||typeofrequest.s!=="string"||request.s.length>2048||(request.n!==1&&request.n!==2))return"E";"#,
        r#"at.every((n)=>typeofn==="number"&&n>=0&&n<=1))point=[at[0]*innerWidth,at[1]*innerHeight];"#,
    ] {
        if !compact.contains(required) {
            return Err(format!("the recipes lost {required}"));
        }
    }
    check_under(&compact)?;
    if !compact.contains(r#"if(encoded==="Q1:captions")returncaptions();"#)
        || compact.contains(".mode=")
        || !compact.contains(r#"if(encoded==="Q1:kind")returnpageKind();"#)
        || compact.matches("\"Q1:").count() != 22
    {
        return Err("the recipes gained an invocation".to_owned());
    }
    for forbidden in PAGE_FORBIDDEN
        .iter()
        .chain(["Function(", "postMessage"].iter())
    {
        if source.contains(forbidden) {
            return Err(format!("the recipes acquired {forbidden}"));
        }
    }
    Ok(())
}

/// What is under the hand is looked at without a press of the person's, so
/// what a field or an editable part holds is never read, and a protected one
/// gives nothing.
fn check_under(compact: &str) -> Result<(), String> {
    let under = compact
        .split_once("functionunder(encoded){")
        .and_then(|(_, rest)| rest.split_once("//----Theperson'spick"))
        .map(|(under, _)| under)
        .ok_or("the recipes lost what is under the hand")?;
    for required in [
        // All that is asked of a field: its label, its names, its hint.
        r#"if(field){kind="field";target=field;secret=protectedField(field);constlabelled=field.labels&&field.labels[0];name=(labelled&&squeeze(visibleText(labelled,false),MAX_LABEL))||named(field)||squeeze(attribute(field,"placeholder"),MAX_LABEL)||"Field";//Whatafieldholdsisneverread.}elseif(button||link){"#,
        r#"(target.tagName==="INPUT"?squeeze(target.value,MAX_LABEL):"")"#,
        r#"if(secret){name="Protectedfield";text="";}"#,
    ] {
        if !under.contains(required) {
            return Err(format!("what is under the hand lost {required}"));
        }
    }
    // The one value is a button's own word, and words are read only without
    // what somebody is writing.
    if under.matches(".value").count() != 1
        || under.matches("visibleText(").count() != under.matches(",false)").count()
        || under.contains("textContent")
        || under.contains("innerText")
        || under.contains("selectionStart")
        || !compact.contains(r#"functionvisibleText(root,drafts=true){constwritten=(element)=>element.isContentEditable||element.matches(WRITTEN);if(!drafts&&(root.isContentEditable||root.closest(WRITTEN)))return"";"#)
        || !compact.contains(r#"constWRITTEN="[role~=textboxi],[role~=searchboxi],[role~=comboboxi],[aria-multiline=truei]";"#)
        || !compact.contains(r#"[contenteditable]:not([contenteditable=false]),[role=textbox],[role=searchbox],[role=combobox],[aria-multiline=true]";"#)
        || !compact.contains(r#"if(SKIP.has(node.tagName)||node.tagName==="OPTION"||(drafts?node.isContentEditable&&protectedField(node):written(node))||hidden(node))returnNodeFilter.FILTER_REJECT;"#)
        || !compact.contains(r#"constSKIP=newSet(["SCRIPT","STYLE","NOSCRIPT","TEMPLATE","TEXTAREA","INPUT","SELECT","OPTION","#)
    {
        return Err("what is under the hand reads what somebody is writing".to_owned());
    }
    Ok(())
}

/// The shared picker: the only place the reader's program creates elements,
/// and only its own, in closed shadow roots.
fn check_kit(source: &str) -> Result<(), String> {
    let compact = compact(source);
    for required in [
        "constcreateNode=Document.prototype.createElement;",
        "attachShadow({mode:\"closed\"})",
        "constpickerKit=(()=>{",
        "returnObject.freeze({",
    ] {
        if !compact.contains(required) {
            return Err(format!("the shared picker lost {required}"));
        }
    }
    if compact.matches("createElement").count() != 1
        || compact.matches("attachShadow(").count() != 2
        || compact.matches("attachShadow({mode:\"closed\"})").count() != 2
    {
        return Err("the shared picker creates elements another way".to_owned());
    }
    for forbidden in PAGE_FORBIDDEN
        .iter()
        .filter(|forbidden| **forbidden != "createElement" && **forbidden != "innerHTML")
        .chain(["Function(", "postMessage", "document.cookie", ".innerHTML"].iter())
    {
        if source.contains(forbidden) {
            return Err(format!("the shared picker acquired {forbidden}"));
        }
    }
    Ok(())
}

fn check_serve(source: &str) -> Result<(), String> {
    let compact = compact(source);
    for required in [
        "handlers.zephiumPageAssistV1",
        "[\"P1\"]",
        "request===\"S1\")return;",
        "request.startsWith(\"Q1:\")?zephiumAssist.recipe(request):awaitzephiumRuntime.invoke(request)",
        "[\"R1:\"+result]",
        "if(acknowledgement!==\"A1\")return;",
    ] {
        if !compact.contains(required) {
            return Err(format!("the reader's pull loop lost {required}"));
        }
    }
    for forbidden in PAGE_FORBIDDEN
        .iter()
        .chain(["Function(", "document"].iter())
    {
        if source.contains(forbidden) {
            return Err(format!("the reader's pull loop acquired {forbidden}"));
        }
    }
    Ok(())
}

fn check_recipe_grammar(source: &str) -> Result<(), String> {
    let compact = compact(production(source));
    for required in [
        "constSELECTION:&str=\"Q1:selection\";",
        "constOUTLINE:&str=\"Q1:outline\";",
        "constSPOT:&str=\"Q1:spot\";",
        "Kind::Spot=>MAX_SPOT_WIRE_BYTES,",
        "constMARK_PLACE:&str=\"Q1:markplace\";",
        "Kind::MarkPlace=>64,",
        "constMARK_PREFIX:&str=\"Q1:mark:\";",
        "letjson=serde_json::to_string(quote).ok()?;",
        "encoded:format!(\"{MARK_PREFIX}{json}\"),",
        "Kind::Selection=>MAX_SELECTION_WIRE_BYTES,",
        r#"letdata=serde_json::to_string(&(url,request)).ok()?;(data.len()<=8192).then(||Self{kind:Kind::Workflow,encoded:format!("Q1:workflow:{data}"),})"#,
        "Kind::Outline|Kind::Workflow=>MAX_OUTLINE_WIRE_BYTES,",
        "Kind::Mark|Kind::Touched|Kind::Short=>1,",
        "Kind::Pick=>MAX_PICK_WIRE_BYTES,",
        // Marks carry only facts Rust serialised from its own read.
        "letjson=serde_json::to_string(&serde_json::json!({\"r\":reduce_motion,\"m\":entries})).ok()?;",
        "ifbytes.len()>limit{returnNone;}",
    ] {
        if !compact.contains(required) {
            return Err(format!("the recipe grammar lost {required}"));
        }
    }
    if !compact.contains("constTOUCHED:&str=\"Q1:touched\";") {
        return Err("the recipe grammar lost the person's-input recipe".to_owned());
    }
    for required in [
        "constQUOTES_PREFIX:&str=\"Q1:quotes:\";",
        "constUNDER_PREFIX:&str=\"Q1:under:\";",
        "constRING_PREFIX:&str=\"Q1:ring:\";",
        "constUNRING_PREFIX:&str=\"Q1:unring:\";",
        "constMAX_QUOTES:usize=3;",
        "constMAX_UNDER_TEXT_CHARS:usize=600;",
        "constMAX_UNDER_WIRE_BYTES:usize=8*1_024;",
        "letfine=!quotes.is_empty()&&quotes.len()<=MAX_QUOTES&&quotes.iter().all(|quote|Self::mark(quote).is_some());if!fine{returnNone;}Some(Self{kind:Kind::Marks{placing:true},encoded:format!(\"{QUOTES_PREFIX}{}\",serde_json::to_string(&quotes).ok()?),})",
        "ifat.is_some_and(|at|!at.iter().all(|n|(0.0..=1.0).contains(n))){returnNone;}Some(Self{kind:Kind::Under,encoded:format!(\"{UNDER_PREFIX}{}\",serde_json::to_string(&at).ok()?),})",
        "ifselector.is_empty()||selector.len()>MAX_PICK_SELECTOR_BYTES||!(1..=2).contains(&n){returnNone;}letjson=serde_json::json!({\"s\":selector,\"n\":n,\"r\":reduce_motion});Some(Self{kind:Kind::Ring,encoded:format!(\"{RING_PREFIX}{json}\"),})",
        "Self{kind:Kind::Short,encoded:format!(\"{UNRING_PREFIX}{}\",n.unwrap_or(0)),}",
        "Kind::Marks{..}=>MAX_MARKS_WIRE_BYTES,",
        "Kind::Under=>MAX_UNDER_WIRE_BYTES,",
        "Kind::Ring=>1,",
        // Only numbers among those asked for come back of the quotes.
        ".filter_map(|n|n.parse().ok()).filter(|n|(1..=asked).contains(&usize::from(*n)))",
        // A protected field is emptied here as well, whatever the page says.
        "letprotected=object.get(\"p\")?.as_bool()?;",
        "label:ifprotected{\"Protectedfield\".into()}else{words(\"l\",MAX_PICK_LABEL_CHARS)?},text:ifprotected{String::new()}else{words(\"t\",MAX_UNDER_TEXT_CHARS)?},",
    ] {
        if !compact.contains(required) {
            return Err(format!("the recipe grammar lost {required}"));
        }
    }
    if !compact.contains(r#"Self{kind:Kind::Captions,encoded:"Q1:captions".to_owned(),}"#)
        || !compact.contains("Kind::Captions=>128*1024+2,")
        || !compact.contains(r#"Self{kind:Kind::Category,encoded:"Q1:kind".to_owned(),}"#)
        || !compact.contains("Kind::Category=>10,")
        || !compact.contains("Kind::Category=>crate::page_reader::PageKind::parse(text)")
        || compact.matches("Self{kind:Kind::").count() != 22
    {
        return Err("the recipe grammar gained an invocation".to_owned());
    }
    Ok(())
}

fn check_macos_reader(source: &str) -> Result<(), String> {
    let whole = compact(source);
    for header in NATIVE_HEADER {
        if !whole.contains(header) {
            return Err(format!("the macOS reader lost {header}"));
        }
    }
    let production = compact(production(source));
    for required in [
        "WKUserScriptInjectionTime::AtDocumentStart,true,&self.world,",
        "WKContentWorld::worldWithName(&name,mtm)",
        "format!(\"{WORLD_PREFIX}{:016x}{:016x}\",high.finish(),low.finish())",
        "_removeAllUserScriptsAssociatedWithContentWorld",
        "respondsToSelector:sel!(_removeAllUserScriptsAssociatedWithContentWorld:)",
        "browse_channel(",
        "letmessage=matchpull.token{Some(_)=>RESTART.to_owned(),None=>format!(\"{token}\\n{}\",first_program()),};",
        "#[cfg(feature=\"page-reader-probe\")]ifprobe::take_broken_start(){return\"throw0;\";}",
        "constMAX_STARTS:u8=2;",
        "answer(reply,iffailed<MAX_STARTS{RETRY}else{STOP});",
        "iftoken.is_some()&&self.pull.is_some(){let_=answer(reply,STOP);return;}",
        "program.push_str(installation);",
        "program.push_str(KIT);",
        r#"constRECIPES:&str=concat!(include_str!("../workflow.js"),"\n",include_str!("../page_reader_recipes.js"));"#,
        "program.push_str(RECIPES);",
        "program.push_str(SERVE);",
        "letinstallation=zephium_agentic::SEMANTIC_RUNTIME_PROGRAM.installation_source();",
        "message.world()",
        "message.name()",
        "message.webView()",
        "message.frameInfo()",
        "frame.isMainFrame()",
        "Retained::as_ptr(&world)!=Retained::as_ptr(&ivars.world)",
        "!same_view(webview.as_deref())",
        "!same_view(frame_webview.as_deref())",
        "letlimit=BOOT_INSTANTIATED.len()+TOKEN_HEX;",
        "body.lengthOfBytesUsingEncoding(NSUTF8StringEncoding)>limit",
        "token.len()==TOKEN_HEX&&token.bytes().all(|b|b.is_ascii_hexdigit())",
        "ifbody!=BOOT_FRESH&&body!=BOOT_FAILED&&!token_shaped{refuse(reply);return;}",
        "ifself.channel.as_ref().is_some_and(|channel|channel.epoch!=epoch){self.stop_channel();}",
        "if(self.committed_now)()!=Some(epoch)||self.committed!=Some(epoch){op.fail(PageReadFailure::PageChanged);",
        "Ok(_)ifcommitted_now()!=Some(epoch)=>{Err(PageReadFailure::PageChanged)}",
        "done(answer.filter(|_|committed_now()==Some(epoch)));",
        // Steps: prepared against the live page, re-admitted at the handoff
        // only while the same document is committed, run as the runtime's
        // fixed recipe and never as native input.
        "crate::page_reader::read::person_action(",
        // A step is prepared only against the read it was planned on.
        "letstored=crate::page_reader::planned_read(tab,read)",
        "super::semantic_action::dispatch_closed(",
        "Some(Box::new(move||{still()==Some(epoch)&&crate::page_reader::planned_read(tab,read).is_some_and(|p|p.admitted())})),",
        "crate::host::page_reader::report_human_input(tab);",
    ] {
        if !production.contains(required) {
            return Err(format!("the macOS reader lost {required}"));
        }
    }
    for forbidden in [
        "NSEvent",
        "keyDown",
        "mouseDown",
        "CGEvent",
        "dispatch_guarded(",
    ] {
        if production.contains(forbidden) {
            return Err(format!(
                "the macOS reader acquired native input {forbidden}"
            ));
        }
    }
    // Native answers a pull only with a fixed token or the fixed program.
    let answers = production.matches("answer(").count();
    if answers != 9 {
        return Err(format!(
            "the macOS reader answers pulls from {answers} places; review each before re-pinning"
        ));
    }
    for answer in [
        "answer(reply,STOP)",
        "answer(pull.reply,STOP)",
        "answer(pull.reply,&message)",
    ] {
        if !production.contains(answer) {
            return Err(format!("the macOS reader lost {answer}"));
        }
    }
    if production.matches("include_str!(").count() != 5 {
        return Err("the macOS reader gained a program source".to_owned());
    }
    for forbidden in EVALUATION
        .iter()
        .chain(["std::env", "println!", "eprintln!"].iter())
    {
        if production.contains(forbidden) {
            return Err(format!("the macOS reader acquired {forbidden}"));
        }
    }
    Ok(())
}

fn check_windows_reader(source: &str, protocol: &str) -> Result<(), String> {
    let whole = compact(source);
    for header in NATIVE_HEADER {
        if !whole.contains(header) {
            return Err(format!("the Windows reader lost {header}"));
        }
    }
    let production = compact(production(source));
    for required in [
        "letunpredictable=windows_core::GUID::new().ok()?.to_u128();",
        "SemanticWorldName::from_nonce(epoch,unpredictable).ok()",
        "self.world=next_world_name();",
        "discovery.create_world_command()",
        "install_runtime_in_context_command(&context)",
        "install_page_recipes_in_context_command(context)",
        "Self::Read{invocation,..}=>invoke_runtime_command(context,invocation).ok(),",
        "Self::Recipe{recipe,..}=>invoke_page_recipe_command(context,recipe).ok(),",
        "ifself.in_flight.is_some(){",
        "if(self.committed_now)()!=Some(epoch)||self.committed!=Some(epoch){op.fail(PageReadFailure::PageChanged);",
        "if(self.committed_now)()!=Some(current.epoch){returncurrent.serving.fail(PageReadFailure::PageChanged);}",
        "self.fail_current(PageReadFailure::PageChanged);self.forget_document();",
        "}=>invoke_action_recipe_command(context,&prepared.invocation).ok(),",
        "crate::page_reader::read::person_action(",
        "letstored=crate::page_reader::planned_read(self.tab(),read)",
        "crate::host::page_reader::report_human_input(tab);",
    ] {
        if !production.contains(required) {
            return Err(format!("the Windows reader lost {required}"));
        }
    }
    for forbidden in ["prepare_action_command", "next_action_command", "Input."] {
        if production.contains(forbidden) {
            return Err(format!(
                "the Windows reader acquired native input {forbidden}"
            ));
        }
    }
    // Every CDP byte comes from the closed protocol module.
    for forbidden in EVALUATION.iter().chain(
        [
            "json!",
            "\"userGesture\"",
            "AddScriptToExecuteOnDocumentCreated",
            "PostWebMessage",
            "Runtime.evaluate",
            "std::env",
            "println!",
            "eprintln!",
        ]
        .iter(),
    ) {
        if production.contains(forbidden) {
            return Err(format!("the Windows reader acquired {forbidden}"));
        }
    }
    let protocol = compact(protocol);
    for required in [
        r#"constPAGE_RECIPES_SOURCE:&str=concat!(include_str!("../host/picker_kit.js"),"\n",include_str!("workflow.js"),"\n",include_str!("page_reader_recipes.js"));"#,
        "constPAGE_RECIPE_FUNCTION:&str=\"function(encoded){returnglobalThis.__zephiumPageAssistV1.recipe(encoded);}\";",
        "\"arguments\":[{\"value\":recipe.as_str()}],",
        ".and_then(|value|recipe.decode(value.as_bytes()))",
        "pub(crate)fninvoke_action_recipe_command(",
    ] {
        if !protocol.contains(required) {
            return Err(format!("the Windows recipe protocol lost {required}"));
        }
    }
    if protocol.contains("\"userGesture\":true") {
        return Err("the Windows recipe protocol grants user activation".to_owned());
    }
    Ok(())
}

fn check_host(host: &str, construction: &str, engine: &str) -> Result<(), String> {
    let host = compact_code(production(host));
    for required in [
        "policy().is_some_and(|policy|!(policy.sensitive)(target))",
        // Reading goes through `admits` alone.
        "fnreader_target(&self,id:ItemId,epoch:u64)->Result<String,PageReadFailure>{self.target_where(id,epoch,admits)}",
        "if!admitted(&url){returnErr(PageReadFailure::Unavailable);}",
        "ifletErr(_failure)=self.reader_target(id,epoch){returndone(None);}self.recipe_in(id,epoch,recipe,done)",
        // Pointing by hand also takes a page this computer serves itself.
        "fnpickable(target:&str)->bool{letserved_here=|target:&str|{url::Url::parse(target).is_ok_and(|url|{matches!(url.scheme(),\"http\"|\"https\")&&zephium_core::navigation::is_loopback(&url)})};admits(target)||enabled()&&served_here(target)}",
        "fnpicks_from(&self,id:ItemId,epoch:u64)->Result<String,PageReadFailure>{self.target_where(id,epoch,pickable)}",
        "fnpick_recipe(&mutself,id:ItemId,epoch:u64,recipe:PageRecipe,done:RecipeDone){ifself.picks_from(id,epoch).is_err(){returndone(None);}self.recipe_in(id,epoch,recipe,done)}",
        "ifcommitted.presentation_id().into_raw()!=epoch{returnErr(PageReadFailure::PageChanged);}",
        // Quotes are looked for in what the page says: reading.
        "letSome(recipe)=PageRecipe::quotes(quotes)else{returndone(Vec::new());};self.page_recipe(id,epoch,recipe,",
        // What the hand is on, and our ring around it: pointing.
        "letSome(recipe)=PageRecipe::under(at)else{returndone(None);};self.pick_recipe(id,epoch,recipe,Box::new(move|answer|done(answer.as_deref().and_then(pointed))),);",
        "letSome(recipe)=PageRecipe::ring(selector,n,reduce_motion)else{returndone(false);};self.pick_recipe(id,epoch,recipe,Box::new(move|answer|done(answer.as_deref()==Some(\"1\"))),);",
        "self.pick_recipe(id,epoch,PageRecipe::unring(n),Box::new(|_|{}));",
    ] {
        if !host.contains(required) {
            return Err(format!("the reader host lost {required}"));
        }
    }
    for recipe in ["quotes", "under", "ring", "unring"] {
        if host.matches(&format!("PageRecipe::{recipe}(")).count() != 1 {
            return Err(format!("the reader host gained a use of {recipe}"));
        }
    }
    // The definition and each reviewed use: a new one widens who is let in.
    for (name, uses) in [
        ("target_where(", 3),
        ("pickable", 3),
        ("picks_from(", 3),
        ("pick_recipe(", 9),
        ("recipe_in(", 3),
    ] {
        if host.matches(name).count() != uses {
            return Err(format!("the reader host changed who uses {name}"));
        }
    }
    let construction = compact_code(construction);
    // Anonymous cards retain their own fresh partition and URL checks.
    let engine = compact(engine);
    if !engine.contains("pubfnpublic_card_partition(&self,profile:ProfileId,owner:Option<ProfileId>,proxy:Option<zephium_core::proxy::ProxyServer>,)->Option<Partition>{letid=ProfileId::generate();if!self.register_network(profile,id,owner,proxy){returnNone;}if!self.run(move||{host::try_with(move|host|{host.public_cards.insert(id);")
        || engine.matches("public_cards.insert(").count() != 1
        || !construction.contains("letpublic_card=matches!(partition,Partition::Ephemeral(id)ifself.public_cards.contains(&id));")
        || construction.matches("letpublic_card=").count() != 2
        || !construction.contains("letpublic_card=false;")
        || !construction.contains("if!public_target(url){")
    {
        return Err("the anonymous card reader lost its dedicated partition or URL guard".to_owned());
    }
    let gate = compact(
        r#"
        #[derive(Default)]
        pub(crate) struct TemporaryReader(Option<ProfileId>);
        impl TemporaryReader {
            pub(crate) fn name(&mut self, partition: Partition) {
                if let Partition::Ephemeral(id) = partition
                    && self.0.is_none() && crate::network::owns_route(id) {
                    self.0 = Some(id);
                }
            }
            pub(super) fn forget(&mut self, profile: ProfileId) {
                if self.0 == Some(profile) { self.clear(); }
            }
            pub(super) fn clear(&mut self) { self.0 = None; }
            pub(super) fn allows(&self, partition: Partition, url: &str,
                public_card: bool, workflow: bool, ai_on: bool,) -> bool {
                match partition {
                    Partition::Default(_) | Partition::Persistent(_) => true,
                    Partition::Ephemeral(id) => {
                        public_card || super::workflow::check_page(partition, url)
                            || (ai_on && !workflow && self.0 == Some(id))
                    }
                }
            }
        }
    "#,
    );
    if !host.contains(&gate) || host.matches("TemporaryReader").count() != 2 {
        return Err("the temporary session reader gate changed".to_owned());
    }
    for (platform, setup, view) in [
        (
            "macos",
            "letsettled=navigation.clone();ifpage_of_site{",
            "&crate::platform::imp::native_webview(&view)",
        ),
        ("windows", "", "wry::WebViewExtWindows::webview(&view)"),
    ] {
        let cfg = format!(r#"#[cfg(all(feature="agentic-browser",target_os="{platform}"))]"#);
        let guarded = format!(
            "{cfg}letreader_enabled=super::page_reader::enabled();{cfg}\
             ifself.temporary_reader.allows(partition,url,public_card,workflow,reader_enabled){{\
             letcommitted=navigation.clone();{setup}*page_reader.borrow_mut()=\
             crate::platform::{platform}::browse_reader::BrowseReader::new({view},id.clone(),reader_enabled,"
        );
        if !construction.contains(&guarded) {
            return Err(format!(
                "the {platform} reader lost its private window guard"
            ));
        }
    }
    if construction.matches("BrowseReader::new(").count() != 2 {
        return Err("the page reader gained a construction path".to_owned());
    }
    Ok(())
}

fn check_registration(path: &str, source: &str) -> Result<(), String> {
    const CFG: &str = r#"#[cfg(all(feature="agentic-browser",any(target_os="macos",windows)))]"#;
    let source = compact_code(source);
    let required = match path {
        CARDS => {
            let start = source
                .split_once("implCardHost{")
                .and_then(|(_, body)| body.split_once("pubfnstart("))
                .and_then(|(_, body)| body.split_once("pubfnjoin("));
            if !start.is_some_and(|(start, _)| start.contains("engine.name_temporary_reader("))
                || !source.contains("letprivate=owner.is_some();")
                || !source.contains("private,owner:owner.map(Self::id),")
                || !source.contains(".public_card_partition(self.id(),self.owner,proxy)")
                || !source.contains(&compact(
                    "let partition = if dir.temporary { Partition::Ephemeral(profile.id) }
                     else { Partition::Persistent(profile.id) };",
                ))
            {
                return Err("the temporary profile's ownership changed".to_owned());
            }
            "let public = profile.register_network(&engine)?;
             if profile.dir.temporary && !profile.private {
                 engine.name_temporary_reader(profile.partition);
             }"
            .to_owned()
        }
        ENGINE => format!(
            "{CFG} pub fn name_temporary_reader(&self, partition: Partition) {{
                host::try_with(move |host| host.temporary_reader.name(partition));
            }}"
        ),
        NETWORK => format!(
            "{CFG} pub(crate) fn owns_route(id: ProfileId) -> bool {{
                ROUTES.read().is_ok_and(|routes| routes.proxies.contains_key(&id))
            }}"
        ),
        PROFILES => format!(
            r#"pub(crate) fn erase_profile_data(
                &mut self, profile: ProfileId, completion: Arc<crate::erasure::Completion>,
            ) {{
                #[cfg(any(target_os = "macos", target_os = "windows"))]
                self.forget_certificate_exceptions(profile);
                #[cfg(feature = "agentic-browser")]
                self.public_cards.remove(&profile);
                {CFG} self.temporary_reader.forget(profile);"#
        ),
        LIFECYCLE => format!("fnshutdown_common(&mutself){{{CFG}self.temporary_reader.clear();"),
        _ => {
            return Err(format!(
                "unexpected temporary reader registration in {path}"
            ))
        }
    };
    if !source.contains(&compact(&required)) {
        return Err(format!(
            "temporary reader registration or removal changed in {path}"
        ));
    }
    check_reader_users(path, &source)
}

// Count references, including function pointers, qualified calls and aliases.
fn check_reader_users(path: &str, source: &str) -> Result<(), String> {
    let expected = match path {
        ENGINE | CONSTRUCTION => 2,
        CARDS
        | PROFILES
        | LIFECYCLE
        | "crates/zephium-engine/src/host/mod.rs"
        | "crates/zephium-engine/src/host/dispatch.rs" => 1,
        _ => 0,
    };
    if source.matches("temporary_reader").count() != expected
        || source.matches("name_temporary_reader").count()
            != usize::from(matches!(path, ENGINE | CARDS))
    {
        return Err(format!("unexpected temporary reader access in {path}"));
    }
    Ok(())
}

/// The app check runs in a throwaway ordinary profile, so its one local page
/// needs the reader there. That exception is compiled only into a debug build
/// with the check's feature, and matches one registered profile and address.
fn check_fixture(
    workflow: &str,
    host: &str,
    engine_manifest: &str,
    surface_manifest: &str,
    shell_manifest: &str,
) -> Result<(), String> {
    const CFG: &str = "#[cfg(all(debug_assertions,feature=\"check-app\"))]";
    let workflow = compact(production(workflow));
    for required in [
        "pub(super)staticCHECK_PAGE:std::sync::OnceLock<(ProfileId,String)>=std::sync::OnceLock::new();",
        "pubfncheck_fixture(profile:ProfileId,port:u16)->bool{port!=0&&CHECK_PAGE.set((profile,format!(\"http://127.0.0.1:{port}/workflow\"))).is_ok()}",
        "ifletSome((id,url))=CHECK_PAGE.get()&&partition.profile()==*id{returnmatches!(partition,Partition::Ephemeral(_))&&_url.is_none_or(|u|u==url);}!matches!(partition,Partition::Ephemeral(_))}",
    ] {
        if !workflow.contains(&format!("{CFG}{required}")) {
            return Err("the app check's fixture could exist outside the check".to_owned());
        }
    }
    let exception = format!(
        "pub(super)fncheck_page(partition:Partition,url:&str)->bool{{{CFG}ifletPartition::Ephemeral(id)=partition{{returnCHECK_PAGE.get().is_some_and(|(profile,page)|*profile==id&&page==url);}}let_=(partition,url);false}}"
    );
    // One declaration, one registration and two reads.
    if !workflow.contains(&exception) || workflow.matches("CHECK_PAGE").count() != 4 {
        return Err("the app check's page reader exception widened".to_owned());
    }
    let host = compact(production(host));
    if !host.contains(&format!(
        "{CFG}ifsuper::workflow::CHECK_PAGE.get().is_some_and(|(_,url)|url==target){{returnenabled();}}"
    )) || host.matches("CHECK_PAGE").count() != 1
    {
        return Err("the reader admits more than the app check's page".to_owned());
    }
    // Nothing but the shell's own check feature may switch the fixture on.
    let engine_manifest = compact(engine_manifest);
    let surface_manifest = compact(surface_manifest);
    let shell_manifest = compact(shell_manifest);
    if engine_manifest.matches("check-app").count() != 1
        || !engine_manifest.contains("check-app=[]")
        || surface_manifest.matches("check-app").count() != 2
        || !surface_manifest.contains(r#"check-app=["zephium-engine/check-app"]"#)
        || shell_manifest.matches("check-app").count() != 2
        || !shell_manifest.contains(
            r#"check-app=["dep:serde","dep:serde_json","zephium-page-surface/check-app","#,
        )
        || !shell_manifest.contains("check-app=[\"dep:serde\"")
        || shell_manifest.contains("\"check-app\"")
    {
        return Err("a build other than the app check reaches its fixture".to_owned());
    }
    Ok(())
}

fn check_public(source: &str) -> Result<(), String> {
    let compact = compact(production(source));
    for required in [
        "SemanticReadSensitivityLimit::PublicOnly",
        "SemanticReadBudget::EXTRACTION",
        "if!stored.admitted(){returnErr(PageActFailure::Refused);}",
        "verbatim:fragment.verbatim_text().is_some()",
        "iffield&&!protected=>",
    ] {
        if !compact.contains(required) {
            return Err(format!("the read projection lost {required}"));
        }
    }
    if compact.contains("SemanticReadSensitivityLimit::Sensitive") {
        return Err("the read projection widened past public content".to_owned());
    }
    if compact.contains("SemanticReadBudget::LISTING")
        || compact.contains("SemanticReadBudget::try_new")
    {
        return Err("the read projection outgrew its fixed listing budget".to_owned());
    }
    // Reads are found only by the id a plan carries, so a later read can
    // never stand in for the one a step was planned on.
    if !compact.contains("pubfnplanned_read(tab:ItemId,id:u64)->Option<Arc<PageRead>>")
        || compact.contains("latest_read")
    {
        return Err("the reader lost the binding of steps to their own read".to_owned());
    }
    Ok(())
}

fn check_runtime_recipe(source: &str) -> Result<(), String> {
    let compact = compact(source);
    for required in [
        "Recipe{recipe:crate::platform::page_recipe::PageRecipe,completion:RecipeCompletion,},",
        "Self::Recipe{recipe,..}=>recipe.as_str(),",
        "PendingInvocation::Recipe{recipe,completion}=>(CompletionAction::Recipe{completion,outcome:(self.phase==DocumentPhase::Ready).then(||recipe.decode(bytes)).flatten(),},true,),",
        "pub(crate)fnbrowse_channel(",
    ] {
        if !compact.contains(required) {
            return Err(format!("the pinned runtime lost the reader's closed recipe {required}"));
        }
    }
    Ok(())
}

fn check_probe_gate(manifest: &str) -> Result<(), String> {
    let compact = compact(manifest);
    for required in [
        "page-reader-probe=[\"agentic-browser\"]",
        "name=\"macos-page-reader-probe\"path=\"src/bin/macos_page_reader_probe.rs\"required-features=[\"page-reader-probe\"]",
    ] {
        if !compact.contains(required) {
            return Err(format!("the page reader probe left its feature gate: {required}"));
        }
    }
    Ok(())
}

/// The person-directed seam stays closed: five everyday kinds, its own
/// marked authority built in one place, and used only by the Browse reader.
fn check_person_seam(person: &str, effect: &str, repository: &Path) -> Result<(), String> {
    let person = compact(person);
    for required in [
        "constPERSON_ACTION_KINDS:[SemanticActionKind;5]=[SemanticActionKind::Click,SemanticActionKind::Fill,SemanticActionKind::Select,SemanticActionKind::Press,SemanticActionKind::Scroll,];",
        "if!PERSON_ACTION_KINDS.contains(&action.kind()){",
        "AgentActiveEffect::for_person_directed(action,attempt,id)",
    ] {
        if !person.contains(required) {
            return Err(format!("the person-directed seam lost {required}"));
        }
    }
    let effect = compact(effect);
    if effect.matches("fnfor_person_directed(").count() != 1
        || !effect.contains("manifest_guard:[0x50;32],")
    {
        return Err("person-directed authority drifted".to_owned());
    }
    for root in ["crates"] {
        for path in sources(&repository.join(root))? {
            let text = std::fs::read_to_string(&path)
                .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
            let relative = path
                .strip_prefix(repository)
                .map_err(|_| "source outside the repository".to_owned())?
                .to_string_lossy()
                .replace('\\', "/");
            check_reader_users(&relative, &text)?;
            if text.contains("for_person_directed(")
                && !relative.ends_with("semantic_person.rs")
                && !relative.ends_with("agent_policy/effect.rs")
            {
                return Err(format!("{relative} mints person-directed authority"));
            }
            if text.contains("PersonDirectedAction::prepare(")
                && !PERSON_USERS.contains(&relative.as_str())
                && !relative.ends_with("semantic_person.rs")
            {
                return Err(format!("{relative} prepares a person-directed step"));
            }
        }
    }
    Ok(())
}

fn sources(directory: &Path) -> Result<Vec<std::path::PathBuf>, String> {
    let mut found = Vec::new();
    let entries = std::fs::read_dir(directory)
        .map_err(|error| format!("cannot list {}: {error}", directory.display()))?;
    for entry in entries {
        let path = entry
            .map_err(|error| format!("cannot list {}: {error}", directory.display()))?
            .path();
        if path.is_dir() {
            if path
                .file_name()
                .is_some_and(|name| name == "target" || name == "node_modules")
            {
                continue;
            }
            found.extend(sources(&path)?);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            found.push(path);
        }
    }
    Ok(found)
}

fn production(source: &str) -> &str {
    source
        .find("#[cfg(test)]\nmod tests")
        .map_or(source, |start| &source[..start])
}

fn compact_code(source: &str) -> String {
    source
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .flat_map(str::chars)
        .filter(|c| !c.is_whitespace())
        .collect()
}

fn compact(source: &str) -> String {
    source.chars().filter(|c| !c.is_whitespace()).collect()
}

fn read(repository: &Path, path: &str) -> Result<String, String> {
    std::fs::read_to_string(repository.join(path))
        .map_err(|error| format!("cannot read {path}: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repository_passes() {
        let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        check(&repository).expect("page reader boundary");
    }

    #[test]
    fn reading_cannot_borrow_the_wider_rule_for_pointing() {
        let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let host = read(&repository, HOST).unwrap();
        let construction = read(&repository, CONSTRUCTION).unwrap();
        let engine = read(&repository, ENGINE).unwrap();
        check_host(&host, &construction, &engine).expect("the reader host");
        for (held, loosened) in [
            (
                "self.target_where(id, epoch, admits)",
                "self.target_where(id, epoch, pickable)",
            ),
            ("if !admitted(&url) {", "if false {"),
            (
                "if let Err(_failure) = self.reader_target(id, epoch) {",
                "if let Err(_failure) = self.picks_from(id, epoch) {",
            ),
            (
                "admits(target) || enabled() && served_here(target)",
                "admits(target) || enabled()",
            ),
            (
                "self.pick_recipe(id, epoch, PageRecipe::pick_cancel()",
                "self.recipe_in(id, epoch, PageRecipe::pick_cancel()",
            ),
        ] {
            let changed = host.replacen(held, loosened, 1);
            assert_ne!(changed, host, "{held}");
            assert!(
                check_host(&changed, &construction, &engine).is_err(),
                "{loosened}"
            );
        }
    }

    #[test]
    fn marking_ringing_and_looking_under_the_hand_stay_as_reviewed() {
        let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let [host, construction, engine, recipes, grammar] =
            [HOST, CONSTRUCTION, ENGINE, RECIPES, RECIPE].map(|p| read(&repository, p).unwrap());
        let refused =
            |source: &str, check: &dyn Fn(&str) -> Result<(), String>, all: &[[&str; 2]]| {
                check(source).expect("as reviewed");
                for [held, loosened] in all {
                    let changed = source.replacen(held, loosened, 1);
                    assert_ne!(changed, source, "{held}");
                    assert!(check(&changed).is_err(), "{held} -> {loosened}");
                }
            };
        // Quotes under the rule for pointing, and the hand around both rules.
        let quotes = "return done(Vec::new());\n        };\n        self.page_recipe(";
        let under = "PageRecipe::under(at) else {\n            return done(None);\n        };\n        self.pick_recipe(";
        refused(
            &host,
            &|host| check_host(host, &construction, &engine),
            &[
                [quotes, &quotes.replace("page_recipe", "pick_recipe")],
                [under, &under.replace("pick_recipe", "recipe_in")],
                [".and_then(pointed)", ".and_then(|a| raw(a))"],
            ],
        );
        // Another use, with the counts of the rules kept.
        let twice = host.replacen(
            "PageRecipe::pick_cancel()",
            "PageRecipe::under(None).unwrap()",
            1,
        );
        assert!(check_host(&twice, &construction, &engine).is_err());
        let label = "squeeze(visibleText(labelled, false), MAX_LABEL)";
        refused(
            &recipes,
            &check_recipes,
            &[
                [label, "squeeze(field.value, MAX_LABEL)"],
                [label, "squeeze(labelled.textContent, MAX_LABEL)"],
                [
                    "// What a field holds is never read.",
                    "text = visibleText(field, false);",
                ],
                [
                    "text = visibleText(target, false);",
                    "text = visibleText(target);",
                ],
                [
                    "if (!drafts && (root.isContentEditable || root.closest(WRITTEN))) return \"\";",
                    "",
                ],
                [": written(node))", ": false)"],
                [",[role~=combobox i]", ""],
                ["element.isContentEditable || element.matches(WRITTEN)", "element.isContentEditable"],
                [
                    "if (secret) { name = \"Protected field\"; text = \"\"; }",
                    "",
                ],
                ["quotes.length > 3", "quotes.length > 30"],
                [
                    "if (encoded.startsWith(\"Q1:unring:\"))",
                    "if (encoded.startsWith(\"Q1:words:\")) return visibleText(doc.body);\n    if (encoded.startsWith(\"Q1:unring:\"))",
                ],
            ],
        );
        refused(
            &grammar,
            &check_recipe_grammar,
            &[
                ["MAX_QUOTES: usize = 3", "MAX_QUOTES: usize = 30"],
                ["(0.0..=1.0).contains(n)", "n.is_finite()"],
                ["!(1..=2).contains(&n)", "n == 0"],
                [
                    "MAX_UNDER_WIRE_BYTES: usize = 8 * 1_024",
                    "MAX_UNDER_WIRE_BYTES: usize = 80 * 1_024",
                ],
                [
                    "text: if protected {\n            String::new()",
                    "text: if protected {\n            words(\"t\", 9)?",
                ],
                [
                    "    pub(crate) fn unring(",
                    "    pub(crate) fn words() -> Self {\n        Self { kind: Kind::Pick, encoded: String::new() }\n    }\n\n    pub(crate) fn unring(",
                ],
            ],
        );
    }

    #[test]
    fn private_partitions_and_unreviewed_workflow_actions_are_refused() {
        let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let host = read(&repository, HOST).unwrap();
        let construction = read(&repository, CONSTRUCTION).unwrap();
        let engine = read(&repository, ENGINE).unwrap();
        assert!(check_host(
            &host,
            &construction.replace("self.public_cards.contains(&id)", "true"),
            &engine
        )
        .is_err());
        assert!(check_host(
            &host,
            &construction.replacen(
                "if self\n            .temporary_reader",
                "if true || self.temporary_reader",
                1
            ),
            &engine
        )
        .is_err());
        for (from, to) in [
            ("super::workflow::check_page(partition, url)", "true"),
            (
                "super::workflow::check_page(partition, url)",
                "super::workflow::workflow_allowed(partition, None)",
            ),
            (
                "super::workflow::check_page(partition, url)",
                "cfg!(feature = \"check-app\")",
            ),
        ] {
            let looser = host.replacen(from, to, 1);
            assert_ne!(looser, host);
            assert!(check_host(&looser, &construction, &engine).is_err(), "{to}");
        }
        let workflow = read(&repository, WORKFLOW).unwrap();
        assert!(check_workflow(&format!("{workflow}\nfetch('x')")).is_err());
    }

    #[test]
    fn temporary_reading_cannot_spread_or_outlive_the_profile() {
        let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        for (path, from, to) in [
            (
                CARDS,
                "profile.dir.temporary && !profile.private",
                "profile.dir.temporary",
            ),
            (
                CARDS,
                "profile.dir.temporary && !profile.private",
                "!profile.private",
            ),
            (
                CARDS,
                "self.id(), self.owner, proxy",
                "self.id(), None, proxy",
            ),
            (PROFILES, "self.temporary_reader.forget(profile);", ""),
            (LIFECYCLE, "self.temporary_reader.clear();", ""),
            (NETWORK, "routes.proxies.contains_key(&id)", "true"),
        ] {
            let source = read(&repository, path).unwrap();
            let changed = source.replacen(from, to, 1);
            assert_ne!(changed, source);
            assert!(
                check_registration(path, &changed).is_err(),
                "{path}: {from}"
            );
        }
        let cards = read(&repository, CARDS).unwrap();
        let second = format!("{cards}\nfn extra() {{ engine.name_temporary_reader(private); }}");
        assert!(check_registration(CARDS, &second).is_err());
        assert!(check_reader_users("other.rs", "engine.name_temporary_reader(private);").is_err());
        let [host, construction, engine] =
            [HOST, CONSTRUCTION, ENGINE].map(|p| read(&repository, p).unwrap());
        for from in [
            "self.0 == Some(id)",
            "crate::network::owns_route(id)",
            "ai_on && !workflow",
        ] {
            let changed = host.replacen(from, "true", 1);
            assert_ne!(changed, host);
            assert!(
                check_host(&changed, &construction, &engine).is_err(),
                "{from}"
            );
        }
        let gate = ".allows(partition, url, public_card, workflow, reader_enabled)";
        assert_eq!(construction.matches(gate).count(), 2);
        for (at, gate) in construction.match_indices(gate) {
            let changed = format!(
                "{}{}{}",
                &construction[..at],
                gate.replace("public_card", "true"),
                &construction[at + gate.len()..]
            );
            assert!(check_host(&host, &changed, &engine).is_err());
        }
    }

    #[test]
    fn a_looser_app_check_exception_is_refused() {
        const CFG: &str = "#[cfg(all(debug_assertions, feature = \"check-app\"))]\n";
        let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let [workflow, host, engine, surface, shell] = [
            WORKFLOW_HOST,
            HOST,
            ENGINE_MANIFEST,
            SURFACE_MANIFEST,
            SHELL_MANIFEST,
        ]
        .map(|path| read(&repository, path).unwrap());
        assert!(check_fixture(&workflow, &host, &engine, &surface, &shell).is_ok());
        // Each gate in turn: gone, without the feature, without the debug build.
        for (at, _) in workflow.match_indices(CFG) {
            for gate in [
                "",
                "#[cfg(debug_assertions)]\n",
                "#[cfg(feature = \"check-app\")]\n",
            ] {
                let looser = format!("{}{gate}{}", &workflow[..at], &workflow[at + CFG.len()..]);
                assert!(check_fixture(&looser, &host, &engine, &surface, &shell).is_err());
            }
        }
        for (from, to) in [
            ("*profile == id && page == url", "*profile == id"),
            ("*profile == id && page == url", "page == url"),
            ("*profile == id && page == url", "true"),
            (
                "(partition, url);\n    false",
                "(partition, url);\n    true",
            ),
            (
                "http://127.0.0.1:{port}/workflow",
                "http://example.com:{port}/",
            ),
        ] {
            let looser = workflow.replacen(from, to, 1);
            assert_ne!(looser, workflow);
            assert!(
                check_fixture(&looser, &host, &engine, &surface, &shell).is_err(),
                "{to}"
            );
        }
        assert!(check_fixture(
            &workflow,
            &host.replacen(CFG, "", 1),
            &engine,
            &surface,
            &shell
        )
        .is_err());
        assert!(check_fixture(
            &workflow,
            &host,
            &engine.replace("[features]", "[features]\ndefault = [\"check-app\"]"),
            &surface,
            &shell
        )
        .is_err());
        assert!(check_fixture(
            &workflow,
            &host,
            &engine,
            &surface.replace("[features]", "[features]\ndefault = [\"check-app\"]"),
            &shell
        )
        .is_err());
        assert!(check_fixture(
            &workflow,
            &host,
            &engine,
            &surface,
            &shell.replace("[features]", "[features]\ndefault = [\"check-app\"]")
        )
        .is_err());
    }

    #[test]
    fn a_bigger_or_eval_bootstrap_is_refused() {
        let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let bootstrap = read(&repository, BOOTSTRAP).expect("bootstrap");
        assert!(check_bootstrap(&bootstrap).is_ok());
        assert!(
            check_bootstrap(&format!("{bootstrap}{}", " ".repeat(MAX_BOOTSTRAP_BYTES))).is_err()
        );
        assert!(check_bootstrap(
            &bootstrap.replace("pull();})();", "eval(location.hash);pull();})();")
        )
        .is_err());
        let recipes = read(&repository, RECIPES).expect("recipes");
        assert!(check_recipes(&recipes).is_ok());
        assert!(check_recipes(&format!("{recipes}\nfetch(\"x\")")).is_err());
        let reader = read(&repository, MACOS_READER).expect("reader");
        assert!(check_macos_reader(&reader).is_ok());
        assert!(
            check_macos_reader(&reader.replace("fn title(", "fn evaluateJavaScript(")).is_err()
        );
    }
}
