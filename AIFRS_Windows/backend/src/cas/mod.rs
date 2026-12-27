//! Consolidated account statements (CAS): read on this PC, never sent anywhere.

pub mod pdf;
pub mod read;

pub mod commentary;
#[cfg(test)]
#[path = "../../tests/support/statement.rs"]
pub(crate) mod invented;
pub mod lookup;
pub mod open;
pub mod portfolio;
pub mod report;
pub mod store;
#[cfg(test)]
mod tests;
