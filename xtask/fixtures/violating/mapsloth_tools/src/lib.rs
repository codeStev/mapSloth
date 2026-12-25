#![allow(dead_code, missing_docs, unused_imports)]
//! Violates hexagonal assert_4 (an adapter depending on the app) and
//! external-libraries assert_1 (the built-in tools importing Slint),
//! assert_5 (image), assert_6 (rfd), assert_7 (rmcp), assert_8 (ureq), assert_9 (keyring), assert_10 (rodio), assert_11 (pdf_writer) and assert_12 (wasmtime):
//! all adapter-only.
use mapsloth_app as _;
use slint as _;
use image as _;
use rfd as _;
use rmcp as _;
use ureq as _;
use keyring as _;
use rodio as _;
use pdf_writer as _;
use wasmtime as _;
// hexagonal assert_11: only the UI goes through the session.
use mapsloth_session as _;
