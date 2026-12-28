//! History cases: the pieces a linear modal history uses, kept where a
//! history by direct integration (a4) can take them: a function's value at a time and a load as a function of
//! time (`function`), the time grid (`grid`), each mode's damping (`damping`) and the exact per-mode integration
//! (`modal`), and a case's modal coordinates (`run`).

pub(crate) mod damping;
pub(crate) mod direct;
pub(crate) mod fast;
pub(crate) mod function;
pub(crate) mod grid;
pub(crate) mod modal;
pub(crate) mod results;
pub(crate) mod run;
pub(crate) mod spectrum;
