//! The typeface the look is set in, carried along so every platform draws the
//! same letters. Its name is in the look file.

use std::borrow::Cow;

use gpui::App;

const FILES: [&[u8]; 3] = [
    include_bytes!("../../assets/fonts/geist/Geist-Regular.ttf"),
    include_bytes!("../../assets/fonts/geist/Geist-Medium.ttf"),
    include_bytes!("../../assets/fonts/geist/Geist-SemiBold.ttf"),
];

/// Makes the typeface known. To be called before anything is drawn.
pub fn load(cx: &App) -> gpui::Result<()> {
    cx.text_system()
        .add_fonts(FILES.map(Cow::Borrowed).to_vec())
}
