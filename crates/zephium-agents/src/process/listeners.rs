//! Only offer sockets from the supervised process tree. Text printed by a
//! command cannot make the browser navigate or probe another local service.
use crate::Failure;
use std::net::{IpAddr, SocketAddr};

#[derive(Clone)]
pub struct Listeners {
    #[cfg(target_os = "macos")]
    pub(super) group: i32,
    #[cfg(target_os = "macos")]
    pub(super) life: std::sync::Weak<()>,
    #[cfg(windows)]
    pub(super) job: std::sync::Weak<std::os::windows::io::OwnedHandle>,
}

fn local(ip: IpAddr, port: u16) -> Option<SocketAddr> {
    let ip = match ip {
        IpAddr::V4(v) if v.is_unspecified() => IpAddr::from([127, 0, 0, 1]),
        IpAddr::V6(v) if v.is_unspecified() => IpAddr::V6(std::net::Ipv6Addr::LOCALHOST),
        ip if ip.is_loopback() => ip,
        _ => return None,
    };
    (port > 0).then_some(SocketAddr::new(ip, port))
}
impl Listeners {
    pub fn same_process(&self, other: &Self) -> bool {
        #[cfg(target_os = "macos")]
        {
            self.life.strong_count() > 0 && self.life.ptr_eq(&other.life)
        }
        #[cfg(windows)]
        {
            self.job.strong_count() > 0 && self.job.ptr_eq(&other.job)
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            let _ = other;
            false
        }
    }
    pub async fn addresses(&self) -> Result<Vec<SocketAddr>, Failure> {
        static LIMIT: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(3);
        let _slot = LIMIT.try_acquire().map_err(|_| Failure::Overloaded)?;
        let mut rows = tokio::time::timeout(std::time::Duration::from_secs(2), self.read())
            .await
            .map_err(|_| Failure::SpawnTimeout)??;
        rows.sort_unstable();
        rows.dedup();
        rows.truncate(32);
        Ok(rows)
    }

    #[cfg(target_os = "macos")]
    async fn read(&self) -> Result<Vec<SocketAddr>, Failure> {
        use std::process::Stdio;
        use tokio::io::AsyncReadExt;
        if self.life.strong_count() == 0 {
            return Err(Failure::Spawn);
        }
        let mut child = tokio::process::Command::new("/usr/sbin/lsof")
            .env_clear()
            .args([
                "-nP",
                "-a",
                "-g",
                &self.group.to_string(),
                "-iTCP",
                "-sTCP:LISTEN",
                "-Ftn",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|_| Failure::Spawn)?;
        let mut text = String::new();
        child
            .stdout
            .take()
            .ok_or(Failure::Spawn)?
            .take(65537)
            .read_to_string(&mut text)
            .await
            .map_err(|_| Failure::Protocol)?;
        if text.len() > 65536 {
            return Err(Failure::Overloaded);
        }
        let status = child.wait().await.map_err(|_| Failure::Spawn)?;
        if self.life.strong_count() == 0 || !matches!(status.code(), Some(0 | 1)) {
            return Err(Failure::Spawn);
        }
        let mut v6 = false;
        let mut rows = vec![];
        for line in text.lines() {
            if let Some(kind) = line.strip_prefix('t') {
                v6 = kind == "IPv6";
            }
            if let Some(name) = line.strip_prefix('n') {
                let addr = if let Some(port) = name.strip_prefix("*:") {
                    port.parse().ok().and_then(|port| {
                        local(
                            if v6 {
                                IpAddr::V6(std::net::Ipv6Addr::UNSPECIFIED)
                            } else {
                                IpAddr::from([0, 0, 0, 0])
                            },
                            port,
                        )
                    })
                } else {
                    name.parse::<SocketAddr>()
                        .ok()
                        .and_then(|a| local(a.ip(), a.port()))
                };
                rows.extend(addr)
            }
        }
        Ok(rows)
    }

    #[cfg(windows)]
    async fn read(&self) -> Result<Vec<SocketAddr>, Failure> {
        let job = self.job.clone();
        let rows = tokio::task::spawn_blocking(move || {
            windows_listeners(&job.upgrade().ok_or(Failure::Spawn)?)
        })
        .await
        .map_err(|_| Failure::Spawn)??;
        if self.job.strong_count() == 0 {
            return Err(Failure::Spawn);
        }
        Ok(rows)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    async fn read(&self) -> Result<Vec<SocketAddr>, Failure> {
        Err(Failure::NotInstalled)
    }
}

#[cfg(windows)]
fn windows_listeners(
    job: &std::sync::Arc<std::os::windows::io::OwnedHandle>,
) -> Result<Vec<SocketAddr>, Failure> {
    use ::windows::Win32::{
        Foundation::HANDLE,
        NetworkManagement::IpHelper::*,
        Networking::WinSock::{AF_INET, AF_INET6},
        System::JobObjects::*,
    };
    use std::os::windows::io::AsRawHandle;
    #[repr(C)]
    struct Processes {
        assigned: u32,
        count: u32,
        ids: [usize; 512],
    }
    let mut group = Processes {
        assigned: 0,
        count: 0,
        ids: [0; 512],
    };
    // Same fixed header and pointer-sized array as JOBOBJECT_BASIC_PROCESS_ID_LIST.
    unsafe {
        QueryInformationJobObject(
            Some(HANDLE(job.as_raw_handle())),
            JobObjectBasicProcessIdList,
            (&raw mut group).cast(),
            size_of::<Processes>() as u32,
            None,
        )
    }
    .map_err(|_| Failure::Spawn)?;
    let ids = group
        .ids
        .get(..group.count as usize)
        .ok_or(Failure::Overloaded)?;
    let mut rows = vec![];
    let mut buf = vec![0u32; 65536];
    for family in [AF_INET, AF_INET6] {
        let mut size = (buf.len() * 4) as u32;
        // Both OWNER_PID tables have a DWORD count followed by DWORD-aligned rows.
        if unsafe {
            GetExtendedTcpTable(
                Some(buf.as_mut_ptr().cast()),
                &mut size,
                false,
                family.0.into(),
                TCP_TABLE_OWNER_PID_LISTENER,
                0,
            )
        } != 0
        {
            return Err(Failure::Spawn);
        }
        let width = if family == AF_INET {
            size_of::<MIB_TCPROW_OWNER_PID>()
        } else {
            size_of::<MIB_TCP6ROW_OWNER_PID>()
        } / 4;
        if buf[0] as usize > (buf.len() - 1) / width {
            return Err(Failure::Protocol);
        }
        for chunk in buf[1..].chunks_exact(width).take(buf[0] as usize) {
            let (ip, port, pid) = if family == AF_INET {
                // The selected row fits the checked chunk, all fields are integers.
                let r = unsafe {
                    chunk
                        .as_ptr()
                        .cast::<MIB_TCPROW_OWNER_PID>()
                        .read_unaligned()
                };
                (
                    IpAddr::from(r.dwLocalAddr.to_ne_bytes()),
                    r.dwLocalPort,
                    r.dwOwningPid,
                )
            } else {
                let r = unsafe {
                    chunk
                        .as_ptr()
                        .cast::<MIB_TCP6ROW_OWNER_PID>()
                        .read_unaligned()
                };
                (IpAddr::from(r.ucLocalAddr), r.dwLocalPort, r.dwOwningPid)
            };
            if ids.contains(&(pid as usize)) {
                rows.extend(local(ip, u16::from_be(port as u16)))
            }
        }
    }
    Ok(rows)
}
