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
    let mut input = io::stdin().lock();
    let mut prefix = String::new();
    let mut output = io::stdout().lock();
    let mut last = Value::Null;
    let mut _server = None;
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
            if input.read_line(&mut prefix).unwrap() == 0 {
                return;
            }
            last = serde_json::from_str(&prefix).unwrap();
            prefix.clear();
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
                "{{\"id\":{},\"result\":{{\"thread\":{{\"id\":\"native\",\"turns\":",
                last["id"]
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
