//! This program started once more, to do what would leave memory behind in the
//! one that asks: looking at a picture, reading the words in it and, on a Mac,
//! taking it off the pasteboard. It gets one request on its standard input,
//! answers on its standard output and is gone. It opens no window and no
//! profile, writes no file and no log.

use std::io::{Read, Write};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::{mpsc, OnceLock};
use std::time::Duration;

#[cfg(target_os = "macos")]
use crate::clipboard::Left;
use crate::clipboard::LARGEST_PICTURE;
use crate::{system, Big};

/// The word on the command line that makes this program a helper.
const WORD: &str = "--picture-helper";
/// Longer than this nobody waits, and no helper lives.
const LIMIT: Duration = Duration::from_secs(60);
/// No answer about a picture is longer.
const MOST_ANSWER: usize = 8 << 20;
/// So many letters are read out of a picture.
pub(crate) const MOST_WORDS: usize = 4000;
/// A small picture has no side longer than this.
const LONGEST_SIDE: u32 = 4096;

const LOOK: u8 = b'L';
#[cfg(target_os = "macos")]
const GRAB: u8 = b'G';
const NOTHING: u8 = 0;
const THERE: u8 = 1;
#[cfg(target_os = "macos")]
const TOO_LARGE: u8 = 2;

static USE: OnceLock<()> = OnceLock::new();

/// Only for a program whose `main` calls [`run_if_asked`] first of all.
pub fn use_helper() {
    let _ = USE.set(());
}

/// True when this program was started as a helper, which is then done.
pub fn run_if_asked() -> bool {
    if std::env::args_os().nth(1).is_none_or(|word| word != WORD) {
        return false;
    }
    // Also when the one who asked is gone, it doesn't stay.
    std::thread::spawn(|| {
        std::thread::sleep(LIMIT);
        std::process::exit(1);
    });
    let _ = serve(&mut std::io::stdin().lock(), &mut std::io::stdout().lock());
    true
}

/// What there is to show and to find of a picture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Looked {
    /// The picture made small, as a PNG or a JPEG file.
    pub small: Vec<u8>,
    /// How wide and high it was.
    pub sides: [u32; 2],
    /// What is written in it, where that was asked and can be told.
    pub words: Option<String>,
}

/// Makes a picture small, no side longer than `side`, and reads its words if
/// asked to. It may take long, the first time very long.
pub fn look(picture: &[u8], side: u32, words: bool) -> Option<Looked> {
    if picture.len() > LARGEST_PICTURE || !(1..=LONGEST_SIDE).contains(&side) {
        return None;
    }
    if USE.get().is_none() {
        let (small, sides) = system::shrink(picture, side)?;
        return Some(Looked {
            small,
            sides,
            words: None,
        });
    }
    let mut head = vec![LOOK];
    head.extend(side.to_le_bytes());
    head.push(u8::from(words));
    head.extend((picture.len() as u32).to_le_bytes());
    let mut command = helper()?;
    lower(&mut command);
    ask(command, &[&head, picture], LIMIT, |from| {
        let mut answer = Vec::new();
        from.take(MOST_ANSWER as u64 + 1)
            .read_to_end(&mut answer)
            .ok()?;
        looked(&answer)
    })
}

/// What lies on a pasteboard, taken by a helper, so that the system's own copy
/// of it ends with that. `None` where it has to be read here.
#[cfg(target_os = "macos")]
pub(crate) fn grab(board: &str, count: i64, kind: &str) -> Option<Result<Big, Left>> {
    USE.get()?;
    let mut head = vec![GRAB];
    head.extend(count.to_le_bytes());
    for name in [board, kind] {
        head.extend((name.len() as u32).to_le_bytes());
        head.extend(name.as_bytes());
    }
    ask(helper()?, &[&head], LIMIT, grabbed)
}

fn helper() -> Option<Command> {
    let mut command = Command::new(std::env::current_exe().ok()?);
    command.arg(WORD);
    Some(command)
}

/// Behind everything else, and without a console.
#[cfg(target_os = "windows")]
fn lower(command: &mut Command) {
    use std::os::windows::process::CommandExt as _;
    const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x4000;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(BELOW_NORMAL_PRIORITY_CLASS | CREATE_NO_WINDOW);
}

/// Here a helper lowers itself.
#[cfg(target_os = "macos")]
fn lower(_: &mut Command) {}

/// What this thread does from now on yields to what the person does.
#[cfg(target_os = "macos")]
fn lower_own() {
    const UTILITY: u32 = 0x11;
    unsafe extern "C" {
        fn pthread_set_qos_class_self_np(class: u32, below: i32) -> i32;
    }
    // SAFETY: it takes two numbers and changes only this thread.
    unsafe { pthread_set_qos_class_self_np(UTILITY, 0) };
}

/// A child that is ended and waited for, whatever happens.
struct Thrown(Child);

impl Drop for Thrown {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Starts it, writes the request and lets `read` take the answer. It is ended
/// when that has happened, or when its time is up.
fn ask<T: Send>(
    mut command: Command,
    request: &[&[u8]],
    limit: Duration,
    read: impl FnOnce(&mut ChildStdout) -> Option<T> + Send,
) -> Option<T> {
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = Thrown(command.spawn().ok()?);
    let mut input = child.0.stdin.take()?;
    let mut output = child.0.stdout.take()?;
    let (answered, answer) = mpsc::channel();
    std::thread::scope(|scope| {
        let writes = std::thread::Builder::new().spawn_scoped(scope, move || {
            // One that stops listening is one that gives no answer.
            let _ = request.iter().try_for_each(|part| input.write_all(part));
        });
        let reads = std::thread::Builder::new().spawn_scoped(scope, move || {
            let _ = answered.send(read(&mut output));
        });
        let answer = (writes.is_ok() && reads.is_ok())
            .then(|| answer.recv_timeout(limit).ok().flatten())
            .flatten();
        // Ending it also ends a write or a read that still waits.
        drop(child);
        answer
    })
}

/// The bytes of a frame, taken from the front, every length checked.
struct Frame<'a>(&'a [u8]);

impl<'a> Frame<'a> {
    fn take(&mut self, long: usize) -> Option<&'a [u8]> {
        let (front, rest) = self.0.split_at_checked(long)?;
        self.0 = rest;
        Some(front)
    }

    fn byte(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }

    fn number(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }

    /// A length, and then so many bytes.
    fn part(&mut self, most: usize) -> Option<&'a [u8]> {
        let long = usize::try_from(self.number()?).ok()?;
        (long <= most).then(|| self.take(long)).flatten()
    }
}

fn looked(answer: &[u8]) -> Option<Looked> {
    if answer.len() > MOST_ANSWER {
        return None;
    }
    let mut frame = Frame(answer);
    if frame.byte()? != THERE {
        return None;
    }
    let sides = [frame.number()?, frame.number()?];
    let small = frame.part(MOST_ANSWER)?.to_vec();
    let words = match frame.byte()? {
        0 => None,
        1 => {
            let words = std::str::from_utf8(frame.part(MOST_WORDS * 4)?).ok()?;
            (words.chars().count() <= MOST_WORDS).then(|| words.to_owned())
        }
        _ => return None,
    };
    frame.0.is_empty().then_some(Looked {
        small,
        sides,
        words,
    })
}

#[cfg(target_os = "macos")]
fn grabbed(from: &mut impl Read) -> Option<Result<Big, Left>> {
    let mut status = [0];
    from.read_exact(&mut status).ok()?;
    match status[0] {
        THERE => {
            let mut long = [0; 4];
            from.read_exact(&mut long).ok()?;
            let long = usize::try_from(u32::from_le_bytes(long)).ok()?;
            if !(1..=LARGEST_PICTURE).contains(&long) {
                return None;
            }
            Some(Ok(Big::read_from(from, long)?))
        }
        TOO_LARGE => Some(Err(Left::Large)),
        _ => None,
    }
}

/// The helper's side: one request, one answer.
fn serve(from: &mut impl Read, to: &mut impl Write) -> Option<()> {
    let mut what = [0];
    from.read_exact(&mut what).ok()?;
    match what[0] {
        LOOK => serve_look(from, to),
        #[cfg(target_os = "macos")]
        GRAB => serve_grab(from, to),
        _ => None,
    }
}

fn number(from: &mut impl Read) -> Option<u32> {
    let mut four = [0; 4];
    from.read_exact(&mut four).ok()?;
    Some(u32::from_le_bytes(four))
}

fn serve_look(from: &mut impl Read, to: &mut impl Write) -> Option<()> {
    #[cfg(target_os = "macos")]
    lower_own();
    let side = number(from)?;
    let mut words = [0];
    from.read_exact(&mut words).ok()?;
    let long = usize::try_from(number(from)?).ok()?;
    if long > LARGEST_PICTURE || !(1..=LONGEST_SIDE).contains(&side) {
        return None;
    }
    let picture = Big::read_from(from, long)?;
    let Some((small, sides)) = system::shrink(&picture, side) else {
        return to.write_all(&[NOTHING]).ok();
    };
    let words = (words[0] == 1)
        .then(|| system::words(&picture, sides))
        .flatten()
        .map(|words| words.chars().take(MOST_WORDS).collect::<String>());
    let mut answer = vec![THERE];
    for side in sides {
        answer.extend(side.to_le_bytes());
    }
    answer.extend(u32::try_from(small.len()).ok()?.to_le_bytes());
    answer.extend(small);
    answer.push(u8::from(words.is_some()));
    if let Some(words) = words {
        answer.extend((words.len() as u32).to_le_bytes());
        answer.extend(words.as_bytes());
    }
    to.write_all(&answer).ok()?;
    to.flush().ok()
}

#[cfg(target_os = "macos")]
fn serve_grab(from: &mut impl Read, to: &mut impl Write) -> Option<()> {
    let mut count = [0; 8];
    from.read_exact(&mut count).ok()?;
    let mut name = || {
        let long = usize::try_from(number(from)?).ok()?;
        let name = Big::read_from(from, (long <= 1024).then_some(long)?)?;
        String::from_utf8(name.to_vec()).ok()
    };
    let (board, kind) = (name()?, name()?);
    match system::grab(&board, i64::from_le_bytes(count), &kind) {
        Ok(bytes) => {
            to.write_all(&[THERE]).ok()?;
            to.write_all(&u32::try_from(bytes.len()).ok()?.to_le_bytes())
                .ok()?;
            to.write_all(&bytes).ok()?;
        }
        Err(Left::Large) => to.write_all(&[TOO_LARGE]).ok()?,
        Err(_) => to.write_all(&[NOTHING]).ok()?,
    }
    to.flush().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(small: u32, words: u32) -> Vec<u8> {
        let mut answer = vec![THERE];
        answer.extend(4u32.to_le_bytes());
        answer.extend(2u32.to_le_bytes());
        answer.extend(small.to_le_bytes());
        answer.extend(b"png");
        answer.push(1);
        answer.extend(words.to_le_bytes());
        answer.extend(b"word");
        answer
    }

    #[test]
    fn an_answer_is_taken_only_if_every_length_holds() {
        let whole = answer(3, 4);
        let read = looked(&whole).unwrap();
        assert_eq!((read.sides, &read.small[..]), ([4, 2], &b"png"[..]));
        assert_eq!(read.words.as_deref(), Some("word"));
        for cut in 0..whole.len() {
            assert_eq!(looked(&whole[..cut]), None, "cut at {cut}");
        }
        for wrong in [answer(u32::MAX, 4), answer(3, u32::MAX), answer(2, 4)] {
            assert_eq!(looked(&wrong), None);
        }
        let mut more = whole.clone();
        more.push(0);
        assert_eq!(looked(&more), None);
        assert_eq!(looked(&vec![THERE; MOST_ANSWER + 1]), None);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_picture_off_the_pipe_is_as_long_as_it_says() {
        let read = |bytes: &[u8]| grabbed(&mut &*bytes);
        let mut whole = vec![THERE];
        whole.extend(3u32.to_le_bytes());
        whole.extend(b"abc");
        assert_eq!(read(&whole), Some(Ok(Big::of(b"abc"))));
        assert_eq!(read(&whole[..7]), None);
        assert_eq!(read(&[THERE, 255, 255, 255, 255]), None);
        assert_eq!(read(&[TOO_LARGE]), Some(Err(Left::Large)));
        assert_eq!(read(&[NOTHING]), None);
    }

    /// A request with a length nobody should believe is dropped unread.
    #[test]
    fn the_helper_believes_no_length() {
        let mut request = vec![LOOK];
        request.extend(64u32.to_le_bytes());
        request.push(0);
        request.extend(u32::MAX.to_le_bytes());
        let mut said = Vec::new();
        assert_eq!(serve(&mut &request[..], &mut said), None);
        assert!(said.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn a_child_that_does_not_answer_is_gone() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("number");
        let mut command = Command::new("/bin/sh");
        command
            .args(["-c", "echo $$ > \"$0\"; exec sleep 30"])
            .arg(&file);
        let limit = Duration::from_secs(1);
        let answer = ask(command, &[&vec![0; 1 << 20]], limit, |from| {
            let mut all = Vec::new();
            from.read_to_end(&mut all).ok().map(|_| all)
        });
        assert_eq!(answer, None);
        let number = std::fs::read_to_string(&file).unwrap();
        let there = Command::new("/bin/kill")
            .args(["-0", number.trim()])
            .stderr(Stdio::null())
            .status()
            .unwrap();
        assert!(!there.success(), "the child is still there");
    }
}
