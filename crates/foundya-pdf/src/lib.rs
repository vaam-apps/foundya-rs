//! The text of a PDF from the web.
//!
//! Anyone can write a PDF that takes a reader's memory or never ends. So the bytes are parsed in a child process: this
//! program again, started by [`ChildReader`], with no environment. The child limits its own memory and processor time
//! before it reads a byte ([`run_child`]). Whatever goes wrong there, the service only sees a child that ended.

mod child;
mod read;

pub use child::{ChildReader, run_child};
pub use read::text;
