//! The keyboard as it lies under the hand. A key a person gives to something
//! is a place on it, so it stays where it was when they choose another layout;
//! what is written there is asked of the layout in use.

/// The keys held together with another: Command, or the system's own on a PC,
/// then Shift, Option or Alt, and Control.
pub type Held = [bool; 4];

/// A key by its name on an American keyboard, where that lies on a Mac, and
/// where on a PC.
struct Place(&'static str, u16, u16);

const PLACES: &[Place] = &[
    Place("A", 0, 0x1e),
    Place("B", 11, 0x30),
    Place("C", 8, 0x2e),
    Place("D", 2, 0x20),
    Place("E", 14, 0x12),
    Place("F", 3, 0x21),
    Place("G", 5, 0x22),
    Place("H", 4, 0x23),
    Place("I", 34, 0x17),
    Place("J", 38, 0x24),
    Place("K", 40, 0x25),
    Place("L", 37, 0x26),
    Place("M", 46, 0x32),
    Place("N", 45, 0x31),
    Place("O", 31, 0x18),
    Place("P", 35, 0x19),
    Place("Q", 12, 0x10),
    Place("R", 15, 0x13),
    Place("S", 1, 0x1f),
    Place("T", 17, 0x14),
    Place("U", 32, 0x16),
    Place("V", 9, 0x2f),
    Place("W", 13, 0x11),
    Place("X", 7, 0x2d),
    Place("Y", 16, 0x15),
    Place("Z", 6, 0x2c),
    Place("1", 18, 0x02),
    Place("2", 19, 0x03),
    Place("3", 20, 0x04),
    Place("4", 21, 0x05),
    Place("5", 23, 0x06),
    Place("6", 22, 0x07),
    Place("7", 26, 0x08),
    Place("8", 28, 0x09),
    Place("9", 25, 0x0a),
    Place("0", 29, 0x0b),
    Place("-", 27, 0x0c),
    Place("=", 24, 0x0d),
    Place("[", 33, 0x1a),
    Place("]", 30, 0x1b),
    Place(";", 41, 0x27),
    Place("'", 39, 0x28),
    Place("`", 50, 0x29),
    Place("\\", 42, 0x2b),
    Place(",", 43, 0x33),
    Place(".", 47, 0x34),
    Place("/", 44, 0x35),
    Place("Space", 49, 0x39),
    Place("Enter", 36, 0x1c),
    Place("Tab", 48, 0x0f),
    Place("Backspace", 51, 0x0e),
    Place("Escape", 53, 0x01),
    Place("Delete", 117, 0xe053),
    Place("Home", 115, 0xe047),
    Place("End", 119, 0xe04f),
    Place("PageUp", 116, 0xe049),
    Place("PageDown", 121, 0xe051),
    Place("Left", 123, 0xe04b),
    Place("Right", 124, 0xe04d),
    Place("Down", 125, 0xe050),
    Place("Up", 126, 0xe048),
    Place("F1", 122, 0x3b),
    Place("F2", 120, 0x3c),
    Place("F3", 99, 0x3d),
    Place("F4", 118, 0x3e),
    Place("F5", 96, 0x3f),
    Place("F6", 97, 0x40),
    Place("F7", 98, 0x41),
    Place("F8", 100, 0x42),
    Place("F9", 101, 0x43),
    Place("F10", 109, 0x44),
    Place("F11", 103, 0x57),
    Place("F12", 111, 0x58),
];

impl Place {
    /// Where it lies for this system.
    fn here(&self) -> u16 {
        if cfg!(target_os = "macos") {
            self.1
        } else {
            self.2
        }
    }
}

pub(crate) fn lies(key: &str) -> Option<u16> {
    PLACES.iter().find(|p| p.0 == key).map(Place::here)
}

/// What the key is called that lies here on this system's keyboards.
pub fn name(lies: u16) -> Option<&'static str> {
    PLACES.iter().find(|p| p.here() == lies).map(|p| p.0)
}

/// Every key there is a name for.
pub fn keys() -> impl Iterator<Item = &'static str> {
    PLACES.iter().map(|p| p.0)
}

/// What is written on this key in the layout in use. Nothing for one that
/// writes nothing, or where the layout can't be asked.
pub fn sign(key: &str) -> Option<String> {
    if key.chars().count() != 1 {
        return None;
    }
    // The upper row is called by its numbers, also where they need Shift.
    if key.as_bytes()[0].is_ascii_digit() {
        return Some(key.to_owned());
    }
    let sign = crate::system::sign(lies(key)?)?;
    let sign = sign.trim();
    (!sign.is_empty()).then(|| sign.to_uppercase())
}

/// The key that is being pressed right now and what is held with it, while
/// its press is handled.
pub fn pressed() -> Option<(&'static str, Held)> {
    let (lies, held) = crate::system::pressed()?;
    Some((name(lies)?, held))
}

/// What is held right now, as long as a window of ours has the keyboard and
/// the screen is on. It says nothing of what is typed.
pub fn holding() -> Option<Held> {
    crate::system::holding()
}

/// Whether the system itself does something with these keys.
pub fn is_kept(key: &str, held: Held) -> bool {
    lies(key).is_some_and(|lies| crate::system::is_kept(lies, held))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_place_has_one_name() {
        for (i, a) in PLACES.iter().enumerate() {
            for b in &PLACES[i + 1..] {
                assert!(a.0 != b.0 && a.1 != b.1 && a.2 != b.2, "{} {}", a.0, b.0);
            }
        }
    }
}
