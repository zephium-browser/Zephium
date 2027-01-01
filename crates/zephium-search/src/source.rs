mod date;
mod health;
mod languages;
mod page;
pub(crate) mod row;
mod server;
pub(crate) mod shown;
mod stream;

use crate::*;
pub use health::Broken;
pub use page::*;
pub use server::*;
pub use shown::{is_kept_for_itself, Shown, Still};
pub use stream::replay;

/// Private authorization applies to this request and its continuations only.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Ordinary,
    Private,
    PrivateWithConsent,
}

pub trait Source {
    fn search(
        self,
        request: Request,
        access: Access,
        publish: impl FnMut(&Subject) + Send,
    ) -> impl Future<Output = Result<Subject>> + Send;
}
