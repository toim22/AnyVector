//! Macro projects (.gms) and the VBA language of CorelDRAW macros.

mod cfb;
pub mod ovba;
pub mod vba;

pub use ovba::{read_project, Module, ModuleKind, Project, Protection};
