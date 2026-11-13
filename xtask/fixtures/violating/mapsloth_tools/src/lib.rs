#![allow(dead_code, missing_docs, unused_imports)]
//! Violates hexagonal assert_4 (an adapter depending on the app) and
//! external-libraries assert_1 (the built-in tools importing Slint),
//! assert_5 (image), assert_6 (rfd) and assert_7 (rmcp): all adapter-only.
use mapsloth_app as _;
use slint as _;
use image as _;
use rfd as _;
use rmcp as _;
