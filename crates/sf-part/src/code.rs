//! Where a part gets its code features run: a host for scripts that the program installs, so that
//! the part model need not know any language. A feature whose code is not in a language the
//! host runs, or whose document the host does not allow, fails with a message that says so.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

use sf_kernel::Shape;

/// Whose code it is, for the question whether it may run.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CodeWho {
    /// The document in the session, if it is one.
    pub doc: Option<String>,
    pub path: Option<PathBuf>,
    /// Whether it came from a file (as against made in this session).
    pub from_disk: bool,
}

/// What a script built.
pub struct CodeOutput {
    pub shape: Option<Shape>,
    pub log: Vec<String>,
}

pub trait CodeHost {
    /// May the code of this document run?
    fn allows(&self, who: &CodeWho) -> bool;
    /// Run a script with these parameters (read only to it) and give back what it built, or
    /// why it could not (with the line).
    fn run(
        &self,
        name: &str,
        source: &str,
        scope: &HashMap<String, f64>,
    ) -> Result<CodeOutput, String>;
    /// Changes whenever what `allows` says may have changed, so what was built is built again.
    fn epoch(&self) -> u64;
}

thread_local! {
    static HOST: RefCell<Option<Rc<dyn CodeHost>>> = const { RefCell::new(None) };
}

/// Install the host for this thread (the session's), or take it away.
pub fn set_code_host(host: Option<Rc<dyn CodeHost>>) {
    HOST.with(|h| *h.borrow_mut() = host);
}

pub fn code_host() -> Option<Rc<dyn CodeHost>> {
    HOST.with(|h| h.borrow().clone())
}

/// The host's epoch, 0 without one.
pub fn code_epoch() -> u64 {
    code_host().map_or(0, |h| h.epoch())
}
