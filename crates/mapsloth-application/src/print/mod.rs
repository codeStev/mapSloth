//! Printing maps as a poster (ADR-0091): levels at one square per inch,
//! arranged on a result area, split into sheets to glue together, also
//! double-sided. Pure geometry in millimetres; the print writers and the
//! preview only draw what this module decides.

pub mod arrange;
pub mod bake;
pub mod by_hand;
pub mod job;
pub mod layout;
pub mod model;
pub mod overlay;
pub mod paper;
pub mod sheets;
pub mod tone;
