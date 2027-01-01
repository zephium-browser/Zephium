use serde_json::{json, Value};
use std::{
    env, fs,
    io::{self, BufRead, Read, Write},
    process::{self, Command, Stdio},
    time::Duration,
};

fn main() {
    let args: Vec<_> = env::args().skip(1).collect();
    if args == ["--sleeper"] {
        sleep()
    }
    let path = env::current_exe().unwrap();
    if args == ["--serve"] {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        fs::write(
            path.with_extension("address"),
            listener.local_addr().unwrap().to_string(),
        )
        .unwrap();
        sleep()
    }
    let name = path.file_stem().unwrap().to_str().unwrap();
    if args == ["--version"] {
        println!(
            "{}",
            if name == "claude" {
                "2.1.332"
            } else {
                "0.172.0"
            }
        );
        return;
    }
    let signed_out = path.with_extension("out").exists();
    if signed_out && args == ["login", "status"] {
        println!("Not logged in");
        process::exit(1);
    }
    if signed_out && args == ["auth", "status"] {
        println!("{}", json!({"loggedIn":false}));
        return;
    }
    if args == ["auth", "login"] {
        // It takes a moment, as somebody has to do it.
        std::thread::sleep(Duration::from_millis(300));
        if path.with_extension("refuses").exists() {
            process::exit(1);
        }
        // One that can only ask in a terminal, and one whose page stays open.
        if path.with_extension("asks").exists() {
            eprintln!("Cannot ask here. Run this in a terminal.");
            return;
        }
        if path.with_extension("stays").exists() {
            println!("Opening your browser to sign in");
            std::thread::sleep(Duration::from_secs(600));
        }
        let _ = fs::remove_file(path.with_extension("out"));
        fs::write(path.with_extension("signed"), "").unwrap();
        return;
    }
    if args == ["login", "status"] {
        println!("Logged in");
        return;
    }
    if args == ["auth", "status"] {
        println!("{}", json!({"loggedIn":true}));
        return;
    }
    if args == ["agents", "--json"] {
        println!("[]");
        return;
    }
    let script = fs::read_to_string(path.with_extension("jsonl")).unwrap();
    let mut input = io::stdin().lock();
    let mut prefix = String::new();
    let mut output = io::stdout().lock();
    let mut last = Value::Null;
    let mut _server = None;
    let mut child: Option<process::Child> = None;
    for line in script.lines() {
        let op: Value = serde_json::from_str(line).unwrap();
        if let Some(expected) = op["expect_args"].as_array() {
            assert_eq!(
                args,
                expected
                    .iter()
                    .map(|v| v.as_str().unwrap())
                    .collect::<Vec<_>>()
            );
        }
        if op["reject_stdio"] == true
            && args
                .windows(2)
                .any(|a| a == ["--permission-prompt-tool", "stdio"])
        {
            eprintln!("Unsupported --permission-prompt-tool stdio");
            process::exit(2);
        }
        if op["responsibility"] == true {
            #[cfg(target_os = "macos")]
            unsafe {
                let symbol = libc::dlsym(
                    libc::RTLD_DEFAULT,
                    c"responsibility_get_pid_responsible_for_pid".as_ptr(),
                );
                assert!(!symbol.is_null());
                let responsible: unsafe extern "C" fn(i32) -> i32 = std::mem::transmute(symbol);
                assert_eq!(responsible(libc::getpid()), libc::getpid());
            }
        }
        if let Some(value) = op["stderr"].as_str() {
            eprintln!("{value}")
        }
        if op["read_prefix"] == true {
            let mut byte = [0];
            input.read_exact(&mut byte).unwrap();
            assert_eq!(byte[0], b'{');
            prefix.push('{');
        }
        if let Some(expect) = op.get("read") {
            loop {
                if input.read_line(&mut prefix).unwrap() == 0 {
                    return;
                }
                last = serde_json::from_str(&prefix).unwrap();
                prefix.clear();
                // What is asked for and can be done without goes unanswered
                // unless a script waits for it.
                let method = last["method"].as_str().unwrap_or_default();
                if ["account/rateLimits/read", "skills/list"].contains(&method)
                    && expect["/method"].as_str() != Some(method)
                {
                    continue;
                }
                break;
            }
            for (ptr, v) in expect.as_object().unwrap() {
                assert_eq!(last.pointer(ptr), Some(v), "input field {ptr}")
            }
        }
        if op["expect_eof"] == true {
            let count = io::copy(&mut input, &mut io::sink()).unwrap();
            fs::write(path.with_extension("eof"), count.to_string()).unwrap();
        }
        if op["close_input"] == true {
            #[cfg(unix)]
            unsafe {
                libc::close(libc::STDIN_FILENO);
            }
            #[cfg(windows)]
            unsafe {
                use std::os::windows::io::AsRawHandle;
                let _ = windows::Win32::Foundation::CloseHandle(
                    windows::Win32::Foundation::HANDLE(io::stdin().as_raw_handle()),
                );
            }
        }
        if op["saved_thread"] == true {
            write!(
                output,
                "{{\"id\":{},\"result\":{{\"activePermissionProfile\":{{\"id\":{}}},\"thread\":{{\"id\":\"native\",\"turns\":",
                last["id"], last["params"]["permissions"]
            )
            .unwrap();
            if last["params"]["excludeTurns"] == true {
                write!(output, "[]").unwrap();
            } else {
                let mut history = fs::File::open(path.with_extension("history")).unwrap();
                io::copy(&mut history, &mut output).unwrap();
            }
            writeln!(output, "}}}}}}").unwrap();
        }
        if let Some(error) = op.get("error") {
            writeln!(
                output,
                "{}",
                json!({"jsonrpc":"2.0","id":last["id"],"error":error})
            )
            .unwrap()
        }
        if let Some(body) = op.get("reply") {
            let mut body = body.clone();
            // The box it was told of is the one it is in.
            if let Some(named) = last["params"].get("permissions") {
                body["activePermissionProfile"] = json!({"id": named});
            }
            writeln!(
                output,
                "{}",
                json!({"id":last["id"],"jsonrpc":"2.0","result":body})
            )
            .unwrap()
        }
        if let Some(v) = op.get("emit") {
            for _ in 0..op["repeat"].as_u64().unwrap_or(1) {
                writeln!(output, "{v}").unwrap()
            }
        }
        if op.get("echo").is_some() {
            writeln!(output, "{last}").unwrap()
        }
        if let Some(line) = op["raw"].as_str() {
            for _ in 0..op["repeat"].as_u64().unwrap_or(1) {
                writeln!(output, "{line}").unwrap()
            }
        }
        if op["overlong"] == true {
            for _ in 0..4097 {
                output.write_all(&[b'x'; 4096]).unwrap()
            }
            writeln!(output).unwrap()
        }
        if let Some(key) = op["without_arg"].as_str() {
            assert!(!args.iter().any(|a| a.contains(key)))
        }
        if op["workspace"] == true {
            workspace(&path);
        }
        if op["env_check"] == true {
            assert!(env::vars_os()
                .filter_map(|(k, _)| k.into_string().ok())
                .all(|k| k == "ZEPHIUM_GRANT"
                    || !k.to_ascii_uppercase().starts_with("ZEPHIUM_")
                        && !k.to_ascii_uppercase().starts_with("TAURI_")
                        && k != "CLAUDECODE"));
            assert!(env::var_os("ZEPHIUM_GRANT").is_some());
        }
        if op["serve"] == true {
            child = Some(
                Command::new(&path)
                    .arg("--serve")
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .unwrap(),
            );
        }
        if op["kill_server"] == true {
            let mut server = child.take().unwrap();
            server.kill().unwrap();
            server.wait().unwrap();
        }
        if op["listen"] == true {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            fs::write(
                path.with_extension("address"),
                listener.local_addr().unwrap().to_string(),
            )
            .unwrap();
            _server = Some(listener);
        }
        if op["grandchild"] == true {
            let child = Command::new(&path)
                .arg("--sleeper")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            fs::write(path.with_extension("pid"), child.id().to_string()).unwrap();
            drop(child);
        }
        if op["ignore_term"] == true {
            ignore_term()
        }
        output.flush().unwrap();
        if op["sleep"] == true {
            sleep()
        }
        if let Some(ms) = op["delay_ms"].as_u64() {
            std::thread::sleep(Duration::from_millis(ms))
        }
        if let Some(code) = op["exit"].as_i64() {
            process::exit(code as i32)
        }
    }
    let _ = io::copy(&mut input, &mut io::sink());
}
fn ignore_term() {
    #[cfg(unix)]
    unsafe {
        libc::signal(libc::SIGTERM, libc::SIG_IGN);
    }
}
fn sleep() -> ! {
    ignore_term();
    loop {
        std::thread::park()
    }
}

// Run in the fixture process so only the grant actually delivered by the
// native adapter can be used. No argument or path comes from page content.
fn workspace(path: &std::path::Path) {
    assert!(env::var("ZEPHIUM_CONTROL_CHANNEL")
        .unwrap()
        .starts_with("app.zephium.test-"));
    let cli = std::path::PathBuf::from(env::var_os("ZEPHIUM_CLI").unwrap());
    assert!(cli.is_absolute() && cli.file_stem().unwrap() == "zephium-cli");
    let phase = |s: &str| fs::write(path.with_extension("stage"), s).unwrap();
    let call = |args: &[&str], ok: bool| {
        phase(args[0]);
        let out = Command::new(&cli)
            .arg("--json")
            .args(args)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        if out.status.success() != ok {
            let err = serde_json::from_slice::<Value>(&out.stderr).unwrap_or_default();
            phase(&format!("{} {}", args[0], err["error"]));
            panic!("Unexpected control response")
        }
        if ok {
            serde_json::from_slice::<Value>(&out.stdout).unwrap()
        } else {
            Value::Null
        }
    };
    let id = |reply: Value, kind: &str| {
        reply["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["kind"] == kind)
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    for _ in 0..500 {
        if path.with_extension("offered").exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10))
    }
    let cards = call(&["look"], true);
    let peer = cards["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["title"] == "Review partner")
        .unwrap()["id"]
        .as_str()
        .unwrap();
    call(&["open", "shop1.example/lamp"], true);
    call(&["put", "Review the lamp", "--beside", peer], true);
    let task = id(call(&["plan"], true), "offered");
    let run = id(call(&["take", &task], true), "run");
    call(&["report", "ready", "Review the note", "--run", &run], true);
    call(&["take", &task], false);
    call(&["look", "workspaces"], false);
    call(&["task", "Unapproved assignment"], false);
    phase("mcp");
    let mut mcp = Command::new(cli)
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut tx = mcp.stdin.take().unwrap();
    let mut lines = io::BufReader::new(mcp.stdout.take().unwrap()).lines();
    let mut exchange = |request: Value| {
        writeln!(tx, "{request}").unwrap();
        let Some(id) = request.get("id") else {
            return Value::Null;
        };
        for line in lines.by_ref().take(8) {
            let response: Value = serde_json::from_str(&line.unwrap()).unwrap();
            if response["id"] == *id {
                return response["result"].clone();
            }
        }
        panic!("no tool reply")
    };
    exchange(
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"fixture","version":"1"}}}),
    );
    exchange(json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
    let response = exchange(
        json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"look","arguments":{}}}),
    );
    drop(tx);
    let _ = mcp.kill();
    mcp.wait().unwrap();
    assert!(
        response["isError"] != true
            && response["content"][0]["text"]
                .as_str()
                .is_some_and(|s| s.contains("Review partner"))
    );
    phase("done");
}
