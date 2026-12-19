#![no_std]

#[cfg(feature = "std")]
extern crate std;

pub mod no_std_core;

#[cfg(feature = "std")]
pub mod remote_and_transparent;
