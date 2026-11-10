#![allow(dead_code, missing_docs, unused_imports)]
//! Violates hexagonal assert_3 and external-libraries assert_1, and the naming rules.
use glow as _;
use mapsloth_adapter_file as _;

pub trait Tool {}
pub trait Exporter {}
pub trait Importer {}

/// naming assert_3: a Tool not named *Tool.
pub struct Pencil;
impl Tool for Pencil {}

/// naming assert_4: an Exporter not named *Exporter.
pub struct Uvtt;
impl Exporter for Uvtt {}

/// naming assert_5: an Importer not named *Importer.
pub struct Pack;
impl Importer for Pack {}
