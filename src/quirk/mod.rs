//! Quirk quantum circuit format integration
//!
//! This module provides bidirectional conversion between Quirk's column-based
//! JSON circuit format and Quirin's sequential `Circuit` representation.
//!
//! Quirk URL structure: `https://algassert.com/quirk#circuit={"cols":[[...]]}`
//!
//! # Examples
//!
//! ```
//! use quirin::quirk::parse_quirk_json;
//!
//! let json = r#"{"cols":[["H"],["•","X"]]}"#;
//! let circuit = parse_quirk_json(json).unwrap();
//! assert_eq!(circuit.gates().len(), 2);
//! ```

mod parser;
mod gate_mapping;
pub mod serializer;

pub use parser::{parse_quirk_url, parse_quirk_json, QuirkError};
pub use serializer::{to_quirk_url, to_quirk_json};
