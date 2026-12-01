#![allow(dead_code, missing_docs, unused_imports)]
//! Violates hexagonal assert_1 and external-libraries assert_1.
use glow as _;
use mapsloth_application as _;

pub mod command {
    pub trait Command {}

    /// naming assert_1: a Command not named *Command.
    pub struct Move;
    impl Command for Move {}
}
