#![allow(dead_code, missing_docs, unused_imports)]
//! Violates hexagonal assert_4: adapter depends on the app; and the UI
//! rule: the UI names the core instead of going through the session.
use mapsloth_app as _;
use mapsloth_application as _;
use mapsloth_domain as _;
use mapsloth_plugin_api as _;
