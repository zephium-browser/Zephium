//! Tries the picture helper on this computer. It opens nothing and touches
//! only a pasteboard that nobody else knows.
//!
//! Without a word it copies ten pictures of 2 to 9 MB, one after the other,
//! reads each, has it made small, lets it go and says what memory is counted.
//!
//! `read <picture file> [<where to put the small one>]` prints what the helper
//! finds in a picture.

use std::time::{Duration, Instant};

use zephium_system::clipboard::Content;
use zephium_system::{helper, look, Big, Clipboard};

fn main() {
    if helper::run_if_asked() {
        return;
    }
    helper::use_helper();
    let words: Vec<String> = std::env::args().skip(1).collect();
    match words.first().map(String::as_str) {
        Some("read") => read(&words[1..]),
        _ => measure(),
    }
}

fn read(words: &[String]) {
    let Some(picture) = words.first().and_then(|file| std::fs::read(file).ok()) else {
        println!("no such file");
        return;
    };
    let started = Instant::now();
    let Some(found) = look(&picture, 480, true) else {
        println!("nothing after {:.2?}", started.elapsed());
        return;
    };
    let kind = if found.small.starts_with(&[0xff, 0xd8]) {
        "JPEG"
    } else {
        "PNG"
    };
    println!(
        "{:?}, small: {kind} of {} bytes, after {:.2?}\n{}",
        found.sides,
        found.small.len(),
        started.elapsed(),
        found.words.as_deref().unwrap_or("(no words told)")
    );
    if let Some(to) = words.get(1) {
        println!("kept: {}", std::fs::write(to, &found.small).is_ok());
    }
}

fn measure() {
    const SIZES: [usize; 10] = [50, 21, 73, 32, 90, 41, 62, 26, 81, 55];
    let board = Clipboard::made_up();
    println!("before       {}", footprint());
    for (at, size) in SIZES.into_iter().enumerate() {
        let started = Instant::now();
        let picture = picture(size * 100_000, at % 2 == 0);
        let long = picture.len();
        let content = [Content::Picture(picture)];
        let put = board.put(&content, &[], false).is_some();
        drop(content);
        let copied = board.read();
        let (read, shot, small) = match &copied {
            Ok(copied) => match &copied.content {
                Content::Picture(bytes) => (
                    bytes.len(),
                    copied.shot,
                    look(bytes, 480, false).map_or(0, |found| found.small.len()),
                ),
                _ => (0, false, 0),
            },
            Err(_) => (0, false, 0),
        };
        drop(copied);
        let took = started.elapsed();
        std::thread::sleep(Duration::from_secs(1));
        println!(
            "after {:2}     {}  ({long} bytes, put {put}, read {read}, shot {shot}, \
             small {small}, {took:.0?})",
            at + 1,
            footprint()
        );
    }
    // Nothing large stays on the made-up board.
    board.put(&[Content::Text("done".into())], &[], false);
}

/// A PNG of about this many bytes, written by hand so that making it leaves
/// nothing in memory: the points lie in it unpacked.
fn picture(long: usize, shot: bool) -> Big {
    const WIDE: usize = 1200;
    let row = 1 + WIDE * 3;
    let high = long / row;
    let mut points = Big::room(row * high);
    let mut line = vec![0u8; row];
    let mut noise = long as u32 | 1;
    for y in 0..high {
        for (x, byte) in line.iter_mut().enumerate().skip(1) {
            noise ^= noise << 13;
            noise ^= noise >> 17;
            noise ^= noise << 5;
            *byte = ((x / 16 + y / 8) as u8).wrapping_add((noise & 15) as u8);
        }
        points.extend_from_slice(&line);
    }
    let mut packed = Big::room(points.len() + points.len() / 1000 + 64);
    packed.extend_from_slice(&[0x78, 0x01]);
    let mut blocks = points.chunks(0xffff).peekable();
    while let Some(block) = blocks.next() {
        let size = block.len() as u16;
        packed.extend_from_slice(&[u8::from(blocks.peek().is_none())]);
        packed.extend_from_slice(&size.to_le_bytes());
        packed.extend_from_slice(&(!size).to_le_bytes());
        packed.extend_from_slice(block);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for byte in points.iter() {
        a = (a + u32::from(*byte)) % 65521;
        b = (b + a) % 65521;
    }
    packed.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let mut file = Big::room(packed.len() + 128);
    file.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    let mut head = Vec::new();
    head.extend((WIDE as u32).to_be_bytes());
    head.extend((high as u32).to_be_bytes());
    head.extend([8, 2, 0, 0, 0]);
    piece(&mut file, b"IHDR", &head);
    if shot {
        // As the system marks its pictures of the screen.
        let mark = b"MM\0*\0\0\0\x08\0\0ASCII\0\0\0Screenshot";
        piece(&mut file, b"eXIf", mark);
    }
    piece(&mut file, b"IDAT", &packed);
    piece(&mut file, b"IEND", &[]);
    file
}

fn piece(file: &mut Big, kind: &[u8; 4], data: &[u8]) {
    file.extend_from_slice(&(data.len() as u32).to_be_bytes());
    file.extend_from_slice(kind);
    file.extend_from_slice(data);
    let mut check = !0u32;
    for byte in kind.iter().chain(data) {
        check ^= u32::from(*byte);
        for _ in 0..8 {
            check = (check >> 1) ^ (0xedb8_8320 & (check & 1).wrapping_neg());
        }
    }
    file.extend_from_slice(&(!check).to_be_bytes());
}

/// What the system counts as this program's memory.
#[cfg(target_os = "macos")]
fn footprint() -> String {
    const TASK_VM_INFO: u32 = 22;
    /// Where the footprint stands among the eight byte numbers.
    const FOOTPRINT: usize = 18;
    unsafe extern "C" {
        static mach_task_self_: u32;
        fn task_info(task: u32, what: u32, into: *mut u64, long: *mut u32) -> i32;
    }
    let mut told = [0u64; 64];
    let mut long = 2 * told.len() as u32;
    // SAFETY: there is room for as much as is said.
    let failed = unsafe { task_info(mach_task_self_, TASK_VM_INFO, told.as_mut_ptr(), &mut long) };
    if failed != 0 {
        return "unknown".into();
    }
    format!("{:6.2} MB", told[FOOTPRINT] as f64 / 1_048_576.)
}

#[cfg(not(target_os = "macos"))]
fn footprint() -> String {
    "not measured here".into()
}
