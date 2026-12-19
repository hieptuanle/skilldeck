pub mod manifest;
pub mod paths;
pub mod remote;
pub mod scanner;
pub mod service;
pub mod sync;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Good,
    Busy,
    Warn,
    Bad,
    Muted,
}
