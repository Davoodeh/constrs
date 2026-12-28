#![cfg_attr(doc, doc = include_str!("../README.md"))]
#![cfg_attr(docsrs, feature(doc_cfg))]
#![cfg_attr(doc, warn(missing_docs, rustdoc::missing_crate_level_docs))]

use proc_macro::TokenStream;

mod inner;

/// `const`-time indexing macro (i.e. `&s[I]`).
///
/// Holds two types of indexing:
/// - `s[I]` like `s[1]`
/// - `s[RANGE]` like `s[1..]`
///
/// Implements the ranges below:
/// - `..` (RangeFull)
/// - `a..` (RangeFrom)
/// - `..b` (RangeTo)
/// - `a..b` (Range)
/// - `a..=b` (RangeInclusive)
/// - `..=b` (RangeToInclusive)
#[proc_macro]
pub fn i(input: TokenStream) -> TokenStream {
    todo!()
}
