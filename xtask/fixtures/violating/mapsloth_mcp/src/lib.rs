#![allow(dead_code, missing_docs, unused_imports)]
//! Violates hexagonal assert_4: an adapter (the MCP plugin) depends on the app.
use mapsloth_app as _;
// hexagonal assert_11: only the UI goes through the session.
use mapsloth_session as _;
