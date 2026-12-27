//! The deterministic steps of a run: researcher, analyst and backtester. Ports of the
//! nodes in `backend/agents/nodes`. They take prices and lists already fetched, so
//! they are the same code the parity fixtures and the live app run.

pub mod analyst;
pub mod backtester;
pub mod researcher;
pub mod scenarios;
pub mod whatif;
