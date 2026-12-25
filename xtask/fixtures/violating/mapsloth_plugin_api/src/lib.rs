#![allow(dead_code, missing_docs, unused_imports)]
//! Violates hexagonal assert_3 and external-libraries assert_1, and the naming rules.
use glow as _;
use mapsloth_app as _;

pub trait Tool {}
pub trait Exporter {}
pub trait Importer {}
pub trait Service {}
pub trait VttLink {}
pub trait PrintWriter {}
pub trait MapPackager {}
pub trait MapCommand {}
pub trait ModRuntime {}

/// naming assert_3: a Tool not named *Tool.
pub struct Pencil;
impl Tool for Pencil {}

/// naming assert_4: an Exporter not named *Exporter.
pub struct Uvtt;
impl Exporter for Uvtt {}

/// naming assert_5: an Importer not named *Importer.
pub struct Pack;
impl Importer for Pack {}

/// naming assert_7: a Service not named *Service.
pub struct Server;
impl Service for Server {}

/// naming assert_11: a VttLink not named *VttLink.
pub struct Relay;
impl VttLink for Relay {}

/// naming assert_12: a PrintWriter not named *PrintWriter.
pub struct Pdf;
impl PrintWriter for Pdf {}

/// naming assert_16: a MapPackager not named *MapPackager.
pub struct Bundle;
impl MapPackager for Bundle {}

/// naming assert_17: a MapCommand not named *MapCommand.
pub struct Entry;
impl MapCommand for Entry {}

/// naming assert_18: a ModRuntime not named *ModRuntime.
pub struct Machine;
impl ModRuntime for Machine {}
