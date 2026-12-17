//! Loading many small files at once: startup reads tens of thousands of
//! textures and models with a content pack, and one at a time it waits on
//! each open and read in turn. The helper lives in `saturn-core` so the data
//! crates below this one can read in parallel too.
pub use saturn_core::par::par_map;
