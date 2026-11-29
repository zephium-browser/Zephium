use serde_json::{json, Value};
use std::{
    env, fs,
    io::{self, BufRead, Write},
    process::{self, Command, Stdio},
    time::Duration,
};

fn main() {
    let args: Vec<_> = env::args().skip(1).collect();
    if args == ["--sleeper"] {
        sleep()
    }
    let path = env::current_exe().unwrap();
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
    let mut input = io::stdin().lock().lines();
    let mut output = io::stdout().lock();
    let mut last = Value::Null;
    for line in script.lines() {
        let op: Value = serde_json::from_str(line).unwrap();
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
        if let Some(expect) = op.get("read") {
            let Some(Ok(line)) = input.next() else { return };
            last = serde_json::from_str(&line).unwrap();
            for (ptr, v) in expect.as_object().unwrap() {
                assert_eq!(last.pointer(ptr), Some(v), "input field {ptr}")
            }
        }
        if let Some(body) = op.get("reply") {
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
        if op["env_check"] == true {
            assert!(env::vars_os()
                .filter_map(|(k, _)| k.into_string().ok())
                .all(|k| k == "ZEPHIUM_GRANT"
                    || !k.to_ascii_uppercase().starts_with("ZEPHIUM_")
                        && !k.to_ascii_uppercase().starts_with("TAURI_")
                        && k != "CLAUDECODE"));
            assert!(env::var_os("ZEPHIUM_GRANT").is_some());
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
    while let Some(Ok(_)) = input.next() {}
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
