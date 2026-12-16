//! Generic filter DSL.
//!
//! The UI builds an expression tree defined here; each adapter
//! then translates that tree into its native filter language
//! (Qdrant `Filter`, pgvector SQL WHERE, Chroma where_document, etc.).

pub mod dsl;

pub use dsl::*;
