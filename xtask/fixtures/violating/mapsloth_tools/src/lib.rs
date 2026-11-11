#![allow(dead_code, missing_docs, unused_imports)]
//! Violates hexagonal assert_4 (an adapter depending on the app) and
//! external-libraries assert_1 (the built-in tools importing Slint).
use mapsloth_app as _;
use slint as _;
