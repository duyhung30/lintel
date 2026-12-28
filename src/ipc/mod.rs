//! Control socket: one line in, one line out, over a Unix stream in `$XDG_RUNTIME_DIR`.
//!
//! The bar owns the listener (`App::install_ipc`) and answers from the same `calloop` thread, so
//! a command can never spawn a thread or block the loop: every source is level-triggered and a
//! client that sends nothing simply waits for the next readability event.
//!
//! This module deliberately knows nothing about Wayland: it holds the protocol ([`parse`],
//! [`dispatch`]), the socket path rule, and the byte-level transport ([`Client`], [`request`]).
//! `App` implements [`Host`], which is what makes every command testable without a compositor.

mod proto;
mod transport;

pub use proto::{dispatch, parse, BlAction, Host, MediaAction, TimerAction, VolAction, USAGE};
pub use transport::{bind, request, socket_path, Client, Slots, SocketFile};
