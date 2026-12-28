//! Session Desk, the owner's own program for songs and what is left to do on
//! them: reads its cards and notes, ticks a card and adds one, straight from
//! one program to the other on this PC (see its `local/muelle-link.md`).
//!
//! Song names, cards and notes are private: never log them, never store them.

mod link;
mod model;
mod pipe;
mod program;

pub use link::{Ask, Link, News, new_key};
pub use model::{Card, Column, Desk, Happened, Note, Session, Song, Up, What};
pub use program::Place;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Session Desk no contesta")]
    Slow,
    #[error("ya no se espera la respuesta")]
    Stopped,
    #[error("Session Desk contestó algo que no se entiende")]
    Garbled,
    /// In its own words.
    #[error("Session Desk se negó")]
    Refused(String),
    /// Not running, or gone in the middle.
    #[error(transparent)]
    Windows(#[from] windows::core::Error),
}
