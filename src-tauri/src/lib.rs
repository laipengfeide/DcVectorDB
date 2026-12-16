pub mod adapter;
pub mod adapters;
pub mod capabilities;
pub mod commands;
pub mod embedding;
pub mod filter;
pub mod persistence;
pub mod state;
pub mod types;

// Convenience re-exports for adapter implementors and command handlers
pub use adapter::{VectorAdapter, AdapterRegistry};
pub use capabilities::AdapterCapabilities;
pub use types::*;
