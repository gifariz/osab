//! Thread-independence guards for the sparse factorization and solve thread cutoff
//! (`osab_solver::sparse::MIN_FACTOR_ENTRIES`): small models run their sparse factorizations and
//! solves on one thread below the cut, and results are bit-for-bit identical (`f64::to_bits`) at
//! 1, 4 and the default thread count.
