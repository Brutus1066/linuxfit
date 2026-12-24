//! Will Linux work on this PC?
//!
//! The engine behind the `linuxfit` program and kindware.dev/linuxfit. It takes
//! the parts of a computer and compares them with the tables in which the Linux
//! kernel lists the devices each of its drivers is for.

pub mod alias;
pub mod device;
pub mod input;
pub mod judge;
pub mod report;
#[cfg(feature = "program")]
pub mod scan;
pub mod tables;

#[cfg(test)]
mod judge_tests;
