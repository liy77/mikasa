//! The engine of `@ai`.
//!
//! The VM, the JIT and hosted AOT reach it through the native services (operations 1110 to 1117),
//! generated Rust carries it along, and precise projects import the same classes directly:
//!
//! ```mika
//! import {AiClient, AiEvent} from @ai
//!
//! mut ai = AiClient::create("https://api.openai.com/v1", "gpt-6-luna")
//! ai.api_key(&key)
//! answer = ai.stream_text("Hello").each(&cancel, |event| {
//!     if let AiEvent::Text(piece) = event { print!("{piece}"); }
//!     true
//! })
//! if !answer.ok() { println!("{}", answer.error()) }
//! ```
//!
//! One request speaks the format of whoever answers it: Chat Completions, which most providers
//! and local servers copy, OpenAI's Responses, Anthropic's Messages or Gemini. Streams start at
//! once and arrive in the background, so any number of them can be under way together. The
//! connections are those of `@http`: kept open between requests and shared by all of them.
//!
//! Keys are only sent to the endpoint they were given for, and never written in an error.
#![allow(non_snake_case)]

use mikasa_http as http;

mod client;
mod handles;
mod live;
mod wire;

pub use client::{AiClient, AiRequest};
pub use handles::Handles;
pub use live::{AiEvent, AiResult, AiStream};

#[cfg(test)]
mod tests;
