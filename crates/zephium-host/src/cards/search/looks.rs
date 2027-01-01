//! When an engine may be asked that soon wants to see a person, or how
//! something looks that only has a name: at a person's pace, and no more on a
//! day it turned somebody away.
//! Their own next search would be the one that is asked for a proof.
use super::*;

/// From one page of the engine to the next.
const PACE: Duration = Duration::from_secs(6);

pub(super) struct Looks {
    /// Holds the day it was turned away, for the runs after this one.
    file: PathBuf,
    turn: tokio::sync::Mutex<Option<tokio::time::Instant>>,
}

impl Looks {
    pub fn new(file: PathBuf) -> Self {
        Self {
            file,
            turn: Default::default(),
        }
    }

    /// Runs `look` when it is its turn. What turns it away ends it for today,
    /// and nobody is told: a picture is missing, and that is all.
    pub async fn take<T>(
        &self,
        look: impl Future<Output = zephium_search::Result<T>>,
    ) -> Option<T> {
        let mut last = self.turn.lock().await;
        if self.is_over() {
            return None;
        }
        if let Some(at) = *last {
            tokio::time::sleep_until(at + PACE).await;
        }
        let found = look.await;
        *last = Some(tokio::time::Instant::now());
        use zephium_search::Error;
        if let Err(Error::Wall(_) | Error::Refused) = &found {
            self.end();
        }
        found.ok()
    }

    pub fn end(&self) {
        let _ = std::fs::write(&self.file, today());
    }

    fn is_over(&self) -> bool {
        std::fs::read_to_string(&self.file).is_ok_and(|day| day == today())
    }
}

fn today() -> String {
    jiff::Zoned::now().date().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use zephium_search::{Error, Wall};

    #[tokio::test(start_paused = true)]
    async fn one_that_was_turned_away_is_not_sent_again_that_day() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("looks");
        let looks = Looks::new(file.clone());
        let began = tokio::time::Instant::now();
        assert_eq!(looks.take(async { Ok(1) }).await, Some(1));
        assert_eq!(looks.take(async { Ok(2) }).await, Some(2));
        assert!(began.elapsed() >= PACE);
        // One that found nothing is no refusal.
        let none = looks.take(async { Err::<u8, _>(Error::Unavailable) });
        assert_eq!(none.await, None);
        assert_eq!(looks.take(async { Ok(3) }).await, Some(3));
        let shut = async { Err::<u8, _>(Error::Wall(Wall::Challenge)) };
        assert_eq!(looks.take(shut).await, None);
        // Not even by another window, or after a restart.
        let again = Looks::new(file.clone());
        assert_eq!(again.take(async { Ok(4) }).await, None);
        std::fs::write(&file, "2020-01-01").unwrap();
        assert_eq!(again.take(async { Ok(5) }).await, Some(5));
    }
}
