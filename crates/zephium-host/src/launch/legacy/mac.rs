use super::*;
use std::io::Read;
use std::os::fd::AsRawFd;
use std::os::unix::{
    fs::{FileTypeExt, MetadataExt},
    net::{UnixListener, UnixStream},
};
use std::{fs, path::Path, time::Duration};

fn owned_by_user(pid: i32) -> bool {
    let mut info = std::mem::MaybeUninit::<libc::proc_bsdinfo>::uninit();
    let size = std::mem::size_of_val(&info) as i32;
    // SAFETY: proc_pidinfo writes into the full structure. Read only on a complete result.
    unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDTBSDINFO,
            0,
            info.as_mut_ptr().cast(),
            size,
        ) == size
            && info.assume_init().pbi_uid == libc::geteuid()
    }
}

fn running() -> bool {
    objc2::rc::autoreleasepool(|_| {
        let id = objc2_foundation::NSString::from_str("app.zephium");
        let apps =
            objc2_app_kit::NSRunningApplication::runningApplicationsWithBundleIdentifier(&id);
        apps.iter().any(|app| {
            app.processIdentifier() != std::process::id() as i32
                && !app.isTerminated()
                && owned_by_user(app.processIdentifier())
                && app
                    .executableURL()
                    .and_then(|u| u.lastPathComponent())
                    .is_some_and(|s| {
                        matches!(s.to_string().as_str(), "zephium-desktop" | "Zephium")
                    })
        })
    })
}

pub(super) fn claim(send: Sender<Request>) -> Result<(), Failure> {
    if running() {
        return Err(Failure::Running);
    }
    // SAFETY: geteuid has no preconditions.
    let uid = unsafe { libc::geteuid() };
    let path = Path::new("/tmp/app_zephium_si.sock");
    let listener = bind(path, uid);
    // A racing 1.0 may unlink our listener after its first failed connect.
    if running() {
        return Err(Failure::Running);
    }
    // A listener alone does not establish that this person's 1.0 is running.
    let listener = listener.map_err(|_| Failure::Unavailable)?;
    std::thread::Builder::new()
        .name("legacy-launch".into())
        .spawn(move || loop {
            match listener.accept() {
                Ok((stream, _)) => receive(stream, uid, &send),
                Err(_) => std::thread::sleep(Duration::from_millis(250)),
            }
        })?;
    Ok(())
}

fn bind(path: &Path, uid: u32) -> Result<UnixListener, Failure> {
    match path.symlink_metadata() {
        Ok(meta) => {
            if !meta.file_type().is_socket() || meta.uid() != uid {
                return Err(Failure::Unavailable);
            }
            // Bound even a full accept queue. Never send arguments to a probe.
            let probe = || {
                tokio::runtime::Handle::current().block_on(async {
                    tokio::time::timeout(
                        Duration::from_millis(300),
                        tokio::net::UnixStream::connect(path),
                    )
                    .await
                })
            };
            // The old process can be between bind and listen. Give it
            // another chance before replacing an apparently dead socket.
            for attempt in 0..2 {
                if attempt == 1 {
                    std::thread::sleep(Duration::from_millis(30));
                }
                match probe() {
                    Ok(Err(e)) if e.kind() == io::ErrorKind::ConnectionRefused => {}
                    Ok(Ok(_)) | Err(_) => return Err(Failure::Running),
                    _ => return Err(Failure::Unavailable),
                }
            }
            let now = path.symlink_metadata()?;
            if (now.uid(), now.dev(), now.ino()) != (uid, meta.dev(), meta.ino())
                || !now.file_type().is_socket()
            {
                return Err(Failure::Unavailable);
            }
            fs::remove_file(path)?;
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    let listener = UnixListener::bind(path).map_err(|e| {
        if e.kind() == io::ErrorKind::AddrInUse {
            Failure::Running
        } else {
            Failure::Unavailable
        }
    })?;
    Ok(listener)
}

fn receive(mut stream: UnixStream, uid: u32, send: &Sender<Request>) {
    let (mut peer, mut group) = (0, 0);
    // SAFETY: the accepted socket is live and both output slots are writable.
    if unsafe { libc::getpeereid(stream.as_raw_fd(), &mut peer, &mut group) } != 0 || peer != uid {
        return;
    }
    let deadline = std::time::Instant::now() + Duration::from_secs(1);
    if stream.set_nonblocking(true).is_err() {
        return;
    }
    let mut poll = libc::pollfd {
        fd: stream.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    let mut bytes = Vec::new();
    let mut buf = [0; 4096];
    while let Some(left) = deadline.checked_duration_since(std::time::Instant::now()) {
        // Darwin rejects SO_RCVTIMEO on local sockets. Poll against one
        // deadline so a trickle of bytes cannot monopolise the listener.
        // SAFETY: exactly one live descriptor and one writable pollfd.
        if unsafe { libc::poll(&mut poll, 1, left.as_millis() as i32) } <= 0 {
            return;
        }
        match stream.read(&mut buf) {
            Ok(0) => {
                if let Some(request) = decode(&bytes, false) {
                    let _ = send.try_send(request);
                }
                return;
            }
            Ok(n) if bytes.len() + n <= LIMIT => bytes.extend_from_slice(&buf[..n]),
            _ => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    #[tokio::test]
    async fn legacy_socket_handles_both_orders_stale_and_foreign_owners() {
        tokio::task::spawn_blocking(|| {
            let dir = tempfile::tempdir_in("/tmp").unwrap();
            let path = dir.path().join("test.sock");
            let uid = unsafe { libc::geteuid() };
            let old = UnixListener::bind(&path).unwrap();
            assert_eq!(bind(&path, uid + 1).unwrap_err(), Failure::Unavailable);
            assert_eq!(bind(&path, uid).unwrap_err(), Failure::Running);
            drop(old);
            assert_eq!(bind(&path, uid + 1).unwrap_err(), Failure::Unavailable);
            assert!(path.exists());
            let ours = bind(&path, uid).unwrap();
            let (send, recv) = async_channel::bounded(2);
            for input in [
                b"bad".to_vec(),
                vec![1; LIMIT + 1],
                b"cwd\0\0old\0https://example.org/".to_vec(),
            ] {
                let mut other = UnixStream::connect(&path).unwrap();
                let writer = std::thread::spawn(move || {
                    let _ = other.write_all(&input);
                });
                receive(ours.accept().unwrap().0, uid, &send);
                writer.join().unwrap();
            }
            assert!(matches!(recv.try_recv(),Ok(Request::Show(v)) if v.len()==1));
            assert!(recv.is_empty());
        })
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn legacy_simultaneous_bind_has_one_owner() {
        tokio::task::spawn_blocking(|| {
            let dir = tempfile::tempdir_in("/tmp").unwrap();
            let path = dir.path().join("race.sock");
            let barrier = std::sync::Barrier::new(2);
            std::thread::scope(|s| {
                let old = s.spawn(|| {
                    barrier.wait();
                    UnixListener::bind(&path)
                });
                barrier.wait();
                let new = bind(&path, unsafe { libc::geteuid() });
                assert_ne!(old.join().unwrap().is_ok(), new.is_ok());
            });
        })
        .await
        .unwrap()
    }
}
