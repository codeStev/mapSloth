#![allow(dead_code, missing_docs, unused_imports)]
//! Violates hexagonal assert_4: adapter depends on the app.
use mapsloth_app as _;
// external-libraries assert_4: only the asset adapter may use rusqlite.
use rusqlite as _;
