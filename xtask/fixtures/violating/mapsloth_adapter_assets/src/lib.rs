#![allow(dead_code, missing_docs, unused_imports)]
//! Violates hexagonal assert_4: adapter depends on the app.
use mapsloth_app as _;
// external-libraries assert_3: only render/UI may use glow.
use glow as _;
