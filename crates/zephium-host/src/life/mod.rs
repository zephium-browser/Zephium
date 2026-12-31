//! A made-up person's use of Zephium, written into a throwaway profile through
//! the doors their own actions would use, so that screens can be judged full.
//! Only the drawn scenes and the check build have it.

pub mod clock;
mod draw;
mod words;
mod write;

pub use write::write;

/// How much of a life there is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
    Day,
    Week,
    Month,
    /// For load: 5,000 searches and 100 workspaces.
    Year,
}

impl Size {
    fn days(self) -> u32 {
        match self {
            Self::Day => 1,
            Self::Week => 7,
            Self::Month => 30,
            Self::Year => 365,
        }
    }
    fn searches(self) -> usize {
        match self {
            Self::Day => 16,
            Self::Week => 100,
            Self::Month => 400,
            Self::Year => 5000,
        }
    }
}

/// What `ZEPHIUM_LIFE` asks for: `day`, `week`, `month` or `year`.
pub fn asked() -> Option<Size> {
    match std::env::var("ZEPHIUM_LIFE").ok()?.as_str() {
        "day" => Some(Size::Day),
        "week" => Some(Size::Week),
        "month" => Some(Size::Month),
        "year" => Some(Size::Year),
        other => panic!("ZEPHIUM_LIFE={other}: day, week, month or year"),
    }
}

/// Sets the clock to the first morning. Call it before the profile is made,
/// so that nothing in it is newer than what comes after.
pub fn begin(size: Size) {
    clock::set(clock::end() - i64::from(size.days()) * 86_400_000);
}

/// The same numbers every time.
pub(crate) struct Dice(u64);

impl Dice {
    fn new(seed: u64) -> Self {
        Self(seed)
    }
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}
