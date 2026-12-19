#![allow(dead_code, missing_docs, unused_imports)]
//! Violates hexagonal assert_6 (Session depends on an adapter) and
//! external-libraries assert_1 (the session is core: no Slint).
use mapsloth_adapter_file as _;
use slint as _;
