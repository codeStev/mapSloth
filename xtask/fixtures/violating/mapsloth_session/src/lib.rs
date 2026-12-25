#![allow(dead_code, missing_docs, unused_imports)]
//! Violates hexagonal assert_6 (Session depends on the map file format) and
//! external-libraries assert_1 (the session is core: no Slint).
use sloth_format as _;
use slint as _;
