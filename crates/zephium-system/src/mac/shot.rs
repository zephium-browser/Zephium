//! Whether a picture's file says that it is one of the screen. The system
//! writes that into the pictures it takes, before the points themselves.

pub fn marked(file: &[u8]) -> bool {
    let Some(mut rest) = file.strip_prefix(b"\x89PNG\r\n\x1a\n") else {
        return false;
    };
    // Each piece: how long, what it is, so much of it, and a check number.
    while let Some((long, after)) = rest.split_first_chunk::<4>() {
        let Some((kind, after)) = after.split_first_chunk::<4>() else {
            break;
        };
        let long = u32::from_be_bytes(*long) as usize;
        let Some((data, after)) = after.split_at_checked(long) else {
            break;
        };
        let says = match kind {
            b"IDAT" => break,
            b"eXIf" => has(data, b"ASCII\0\0\0Screenshot"),
            b"iTXt" => {
                data.starts_with(b"XML:com.adobe.xmp\0")
                    && has(data, b"<exif:UserComment>Screenshot")
            }
            _ => false,
        };
        if says {
            return true;
        }
        let Some(after) = after.get(4..) else {
            break;
        };
        rest = after;
    }
    false
}

fn has(data: &[u8], words: &[u8]) -> bool {
    data.windows(words.len()).any(|at| at == words)
}

#[cfg(test)]
mod tests {
    use super::marked;

    fn file(pieces: &[(&str, &[u8])]) -> Vec<u8> {
        let mut file = b"\x89PNG\r\n\x1a\n".to_vec();
        for (kind, data) in pieces {
            file.extend((data.len() as u32).to_be_bytes());
            file.extend(kind.as_bytes());
            file.extend_from_slice(data);
            file.extend([0; 4]);
        }
        file
    }

    const EXIF: &[u8] = b"MM\0*....ASCII\0\0\0Screenshot";
    const XMP: &[u8] =
        b"XML:com.adobe.xmp\0\0\0\0\0<exif:UserComment>Screenshot</exif:UserComment>";

    #[test]
    fn a_picture_of_the_screen_says_so() {
        for mark in [("eXIf", EXIF), ("iTXt", XMP)] {
            assert!(marked(&file(&[("IHDR", &[0; 13]), mark, ("IDAT", b"x")])));
            // What comes after the points isn't looked at.
            assert!(!marked(&file(&[("IDAT", b"x"), mark])));
        }
        assert!(!marked(&file(&[("eXIf", b"Screenshot"), ("iTXt", EXIF)])));
    }

    #[test]
    fn hostile_lengths_are_no_mark() {
        let whole = file(&[("IHDR", &[0; 13]), ("eXIf", EXIF)]);
        // Every cut before the mark is all there.
        for cut in 0..whole.len() - 4 {
            assert!(!marked(&whole[..cut]), "cut at {cut}");
        }
        for long in [u32::MAX, u32::MAX - 3, 1 << 31, 400] {
            let mut wrong = file(&[("eXIf", EXIF)]);
            wrong[8..12].copy_from_slice(&long.to_be_bytes());
            assert!(!marked(&wrong));
        }
    }
}
