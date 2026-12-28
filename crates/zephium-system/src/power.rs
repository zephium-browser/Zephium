//! Where the computer's power comes from.

use crate::system;

/// Whether it is plugged in. A computer without a battery always is.
pub fn on_mains() -> bool {
    system::on_mains()
}
