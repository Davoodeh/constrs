#![cfg_attr(doc, doc = include_str!("../README.md"))]
#![cfg_attr(not(test), no_main, no_std)]
#![cfg_attr(docsrs, feature(doc_cfg))]
#![cfg_attr(doc, warn(missing_docs, rustdoc::missing_crate_level_docs))]

pub mod date;
pub mod email;
pub mod ip;
pub mod num;
pub mod percent_encoding;
pub mod slice;
pub mod url;
pub mod utf8;
