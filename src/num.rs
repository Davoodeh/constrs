//! Holds helpers for primitive number parsing and encoding.
//!
//! Functions with no prefix are for decoding/parsing and functions with `encode_*` are for
//! encoding.
//!
//! Common utilities here work on [`digit`] and number validations (e.g. [`prefix_len`]). There are
//! separate modules for each type (e.g. [`mod@u8`]) which contain a fixed set of utilities for parsing and
//! decoding. See the [`mod@u8`] module for more examples
//!
//! To keep it consistent with the logic of [`char::to_digit`] and [`char::from_digit`], all the
//! parsers and decoders have variable radices that work consistently with radices `2..=36`.
//
// TODO add a trait extension that adds all the functionality here to `char`, `[u8]` and related
// TODO impl encode for types other than u8

use crate::slice::{self, i};

/// A copy of sort_unstable (quicksort) from std to work in const.
///
/// The source is from <https://doc.rust-lang.org/src/core/slice/sort/unstable/mod.rs.html#134> and
/// <https://doc.rust-lang.org/src/core/slice/sort/unstable/quicksort.rs.html> and
/// <https://doc.rust-lang.org/src/core/slice/sort/unstable/heapsort.rs.html>.
///
/// This is not optimized for general usecases.
macro_rules! heapsort {
    ($v:expr, |$ai:ident, $bi:ident| $e:expr) => {{
        let v = $v;
        let len = v.len();
        // https://doc.rust-lang.org/src/core/slice/sort/unstable/quicksort.rs.html
        let mut i = len + len / 2;
        while i > 0 {
            i -= 1;

            let sift_idx = if i >= len {
                i - len
            } else {
                v.swap(0, i);
                0
            };

            // `sift_idx <= len` must be true for this section which is true,
            // this corresponds to sift_down function in the original source.
            {
                let end = if i < len { i } else { len };
                let v = &mut i!(mut v[..end]);
                // sift_down(&mut v[..cmp::min(i, len)], sift_idx, is_less);
                let mut node = sift_idx;
                let len = v.len();
                let v_base = v.as_mut_ptr();
                loop {
                    // Children of `node`.
                    let mut child = 2 * node + 1;
                    if child >= len {
                        break;
                    }

                    // see the original source for this section
                    unsafe {
                        // Choose the greater child.
                        if child + 1 < len {
                            let $ai = *v_base.add(child);
                            let $bi = *v_base.add(child + 1);
                            let e: bool = $e; // ensure the closure-like returned e
                            child += e as usize;
                        }

                        // Stop if the invariant holds at `node`.
                        let $ai = *v_base.add(node);
                        let $bi = *v_base.add(child);
                        let e: bool = $e; // ensure the closure-like returned e
                        if !e {
                            break;
                        }

                        core::ptr::swap(v_base.add(node), v_base.add(child));
                    }

                    node = child;
                }
            }
        }
    }};
}

/// Create a pattern type for a given number collection.
///
/// The number of variants is limited to [`isize::MAX`] * size of `repr` (because of `VARIANTS`
/// vector).
// TODO export
// TODO when exported use also a dedicated error and a try_from implementation
macro_rules! define_valid_items_type {
    (
        $(
            #[repr($ty:ty)]
            $(#[$attrs:meta])*
            $vis:vis enum $ident:ident {
                $(
                    $(#[$field_attrs:meta])*
                    // TODO take only value and if positive make Px and negative Nx (inspired from
                    //      typenum crate). Only if given explictly do it.
                    //      an alternative syntax for it can be `enum $ident (u8 is 1 | 2 | ...)`;
                    $field:ident = $value:expr $(,)?
                )*
            }
        )+
    ) => {$(
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        $(#[$attrs])*
        $vis enum $ident {
            $(
                $(#[$field_attrs])*
                $field = $value,
            )*
        }

        impl $ident {
            /// Holds the sorted (least to most) values of the enum variants.
            pub const VARIANTS: [Self; const { [$($value,)*].len() }] = const {
                let mut buf = [$(Self::$field,)*];
                heapsort!(&mut buf, |a, b| a.as_inner() < b.as_inner());
                buf
            };

            #[cfg(debug_assertions)]
            const _TEST_VARIANTS_SORTED: () = const {
                let mut i = 1;
                while i < Self::VARIANTS.len() {
                    if Self::VARIANTS[i - 1].as_inner() > Self::VARIANTS[i].as_inner() {
                        panic!("variants not sorted correctly");
                    }
                    i += 1;
                }
            };

            /// The minimum numeric value variant.
            pub const MIN: Self = Self::VARIANTS[0];

            /// The maximum numeric value variant.
            pub const MAX: Self = Self::VARIANTS[Self::VARIANTS.len() - 1];

            /// Search the index of this value in [`Self::VARIANTS`] sorted list.
            const fn variant_index_search(&self) -> usize {
                // TODO make this a binary search
                let mut i = 0;
                while i < Self::VARIANTS.len() {
                    if Self::VARIANTS[i].as_inner() == self.as_inner() {
                        return i;
                    }
                    i += 1;
                }
                panic!("not found (must be unreachable)")
            }

            /// Return the index of this value in [`Self::VARIANTS`] sorted list.
            pub const fn variant_index(&self) -> usize {
                match self {
                    $(Self::$field => const { Self::$field.variant_index_search() },)*
                }
            }

            /// Convert the raw value to a variant if valid.
            pub const fn try_from_inner(value: $ty) -> Option<Self> {
                match value {
                    $($value => Some(Self::$field),)*
                    _ => None,
                }
            }

            /// Check every element and return true if all are valid.
            const fn validate_slice(s: &[$ty]) -> bool {
                // validate each item
                let mut i = 0;
                while i < s.len() {
                    if Self::try_from_inner(s[i]).is_none() {
                        return false;
                    }
                    i += 1;
                }
                true
            }

            /// Convert every element of the array (short-circuits on the first invalid).
            pub const fn convert_inner_array<const N: usize>(arr: [$ty; N]) -> Result<[Self; N], [$ty; N]> {
                if !Self::validate_slice(&arr) {
                    return Err(arr);
                }
                // SAFETY: all the elements are validated
                Ok(unsafe { Self::convert_inner_array_unchecked::<N>(arr)})
            }

            /// Cast every element of the slice (short-circuits on the first invalid).
            pub const fn convert_inner_slice(s: &[$ty]) -> Option<&[Self]> {
                if !Self::validate_slice(&s) {
                    return None;
                }
                // SAFETY: all the elements are validated
                Some(unsafe { Self::convert_inner_slice_unchecked(s)})
            }

            /// Cast every element of the slice (short-circuits on the first invalid).
            pub const fn convert_inner_slice_mut(s: &mut [$ty]) -> Option<&mut [Self]> {
                if !Self::validate_slice(&s) {
                    return None;
                }
                // SAFETY: all the elements are validated
                Some(unsafe { Self::convert_inner_slice_mut_unchecked(s)})
            }

            /// Create a new value promising it is a valid variant (`transmute`).
            ///
            /// # Safety
            ///
            /// The element must be valid ([`Self::try_from_inner`] must return [`Some`]).
            pub const unsafe fn from_inner_unchecked(value: $ty) -> Self {
                // SAFETY: User promised it's valid.
                unsafe { core::mem::transmute::<$ty, Self>(value) }
            }

            /// Convert this array to another, promising all the elements are valid.
            ///
            /// # Safety
            ///
            /// All elements must be valid ([`Self::try_from_inner`] must return [`Some`]).
            pub const unsafe fn convert_inner_array_unchecked<const N: usize>(arr: [$ty; N]) -> [Self; N] {
                // SAFETY: User promised it's valid.
                unsafe { *(arr.as_ptr() as *const [Self; N]) }
            }

            /// Convert this array to another, promising all the elements are valid.
            pub const fn convert_array_inner<const N: usize>(arr: [Self; N]) -> [$ty; N] {
                // SAFETY: All variants are valid inner types (transparent)
                unsafe { *(arr.as_ptr() as *const [$ty; N]) }
            }

            /// Cast every element of the slice (short-circuits on the first invalid).
            ///
            /// # Safety
            ///
            /// All elements must be valid ([`Self::try_from_inner`] must return [`Some`]).
            pub const unsafe fn convert_inner_slice_unchecked(s: &[$ty]) -> &[Self] {
                // SAFETY: User promised it's valid.
                unsafe { core::mem::transmute::<&[$ty], &[Self]>(s) }
            }

            /// Convert this array to another, promising all the elements are valid.
            pub const fn convert_slice_inner(s: &[Self]) -> &[$ty] {
                // SAFETY: All variants are valid inner types (transparent)
                unsafe { core::mem::transmute::<&[Self], &[$ty]>(s) }
            }

            /// Cast every element of the slice (short-circuits on the first invalid).
            ///
            /// # Safety
            ///
            /// All elements must be valid ([`Self::try_from_inner`] must return [`Some`]).
            pub const unsafe fn convert_inner_slice_mut_unchecked(s: &mut [$ty]) -> &mut [Self] {
                // SAFETY: User promised it's valid.
                unsafe { core::mem::transmute::<&mut [$ty], &mut [Self]>(s) }
            }

            /// Cast every element of the slice (short-circuits on the first invalid).
            pub const fn convert_slice_inner_mut(s: &mut [Self]) -> &mut [$ty] {
                // SAFETY: All variants are valid inner types (transparent)
                unsafe { core::mem::transmute::<&mut [Self], &mut [$ty]>(s) }
            }

            /// Get the inner value of the struct.
            pub const fn as_inner(self) -> $ty {
                self as $ty
            }

            /// Return the next value before (smaller than) this.
            pub const fn next_down(&self) -> Option<Self> {
                let index = self.variant_index();
                if index == 0 {
                    return None;
                }
                Some(Self::VARIANTS[index - 1])
            }

            /// [`Self::next_down`] but panics if the value is the smallest.
            pub const fn next_down_unchecked(&self) -> Self {
                 // 0 - 1, if wrapped in release, it will be usize::MAX which is an impossible index
                 // as indices in go up to isize::MAX so this will panic regardless and consistently
                Self::VARIANTS[self.variant_index() - 1]
            }

            /// Return the next value after (greater than) this.
            pub const fn next_up(&self) -> Option<Self> {
                let index = self.variant_index();
                if index == const { Self::VARIANTS.len() - 1 } {
                    return None;
                }
                Some(Self::VARIANTS[index + 1])
            }

            /// [`Self::next_down`] but panics if the value is the largest.
            pub const fn next_up_unchecked(&self) -> Self {
                // either overflows or misses which panics regardless and consistently
                Self::VARIANTS[self.variant_index() + 1]
            }
        }

        impl From<$ident> for $ty {
            fn from(value: $ident) -> $ty {
                value.as_inner()
            }
        }
    )+};
}

/// Create a pattern type for a given number range (`pattern_num`, `pattern_type`).
///
/// Do not use this for patterns like unsigned `1..`. For unsigned greater than 1 patterns use the
/// standard `NonZero` types.
///
/// Do not used this for types like `..` (or `..=`). Use the primitive instead.
///
/// See <https://github.com/rust-lang/rust/issues/123646> and
/// <https://github.com/rust-lang/rust/pull/120131>. See also
/// <https://dev-doc.rust-lang.org/stable/src/core/num/niche_types.rs.html>.
// TODO export
macro_rules! define_valid_range_type {
    (__ $max:expr, $ty:expr) => {
        $max
    };

    (__ ,$ty:expr) => {
        $ty
    };

    // TODO add support for named fields.
    (
        $(
            $(#[$attrs:meta])*
            $vis:vis struct $ident:ident(
                $(#[$field_attrs:meta])*
                $ty:ident is $($start:literal)? ..= $($end:expr)?
            );
        )+
    ) => {$(
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        #[repr(transparent)]
        $(#[$attrs])*
        $vis struct $ident($(#[$field_attrs])* $ty);

        impl $ident {
            /// The minimum acceptable value.
            pub const MIN: Self = Self(define_valid_range_type!(__ $($start)?, <$ty>::MIN));

            /// The maximum acceptable value.
            pub const MAX: Self = Self(define_valid_range_type!(__ $($end)?, <$ty>::MAX));

            /// Create a new value promising it is valid (as if given to [`Self::try_from_inner`]).
            ///
            /// # Safety
            ///
            /// The variant must be valid ([`Self::try_from_inner`] must return [`Some`]).
            pub const unsafe fn from_inner_unchecked(value: $ty) -> Self {
                Self(value)
            }

            /// Create a new value if between [`Self::MIN`] and [`Self::MAX`]
            pub const fn try_from_inner(value: $ty) -> Option<Self> {
                $(if value < $start {
                    return None;
                })?
                $(if value > $end {
                   return None;
                })?
                // SAFETY: value range checked
                Some(unsafe { Self::from_inner_unchecked(value) })
            }

            /// Create a value and if \<[`Self::MIN`] use that or \>[`Self::MAX`] use that
            pub const fn from_inner_saturating(value: $ty) -> Self {
                $(if value < $start {
                    return Self::MIN;
                })?
                $(if value > $end {
                    return Self::MAX;
                })?
                // SAFETY: just saturated to the valid range.
                unsafe { Self::from_inner_unchecked(value) }
            }

            /// Get the inner value of the struct.
            pub const fn as_inner(self) -> $ty {
                self.0
            }

            /// Get the reference to the inner value of the struct.
            pub const fn as_inner_ref(&self) -> &$ty {
                &self.0
            }
        }

        impl From<$ident> for $ty {
            fn from(value: $ident) -> $ty {
                value.as_inner()
            }
        }
    )+};
}

define_valid_range_type! {
    /// Reference of the decode function which must support all the values in the range given.
    ///
    /// The range is taken from the standard functions like [`char::from_digit`].
    pub struct EncodeRadix(u8 is ..=36);

    /// Reference of the encode function which must support all the values in the range given.
    ///
    /// The range is taken from the standard functions like [`char::to_digit`].
    pub struct DecodeRadix(u8 is 2..=36);
}

macro_rules! impl_radix_aliases {
    ($ty:ident is 2..=36) => {
        impl_radix_aliases!{
            impl $ty {
                impl_radix_aliases!(items 2..=36);
            }
        }
    };

    ($ty:ident is 0..=36) => {
        impl_radix_aliases!{
            impl $ty {
                impl_radix_aliases!(items 0..=1);
                impl_radix_aliases!(items 2..=36);
            }
        }
    };

    (impl $ty:ty { $($tt:tt)* }) => {
        /// Aliases for safe radix values.
        ///
        /// The names are taken from:
        /// - <https://www.davesfunstuff.com/b-numbers/basenumbers.htm>
        /// - <https://en.wikipedia.org/wiki/List_of_numeral_systems>
        /// - <https://en.wikipedia.org/wiki/0_(number)>, <https://en.wikipedia.org/wiki/1_(number)>,
        ///   <https://en.wikipedia.org/wiki/2_(number)>, <https://en.wikipedia.org/wiki/3_(number)>,
        ///   <https://en.wikipedia.org/wiki/4_(number)>, <https://en.wikipedia.org/wiki/5_(number)>,
        ///   <https://en.wikipedia.org/wiki/6_(number)>, <https://en.wikipedia.org/wiki/7_(number)>,
        ///   <https://en.wikipedia.org/wiki/8_(number)>, <https://en.wikipedia.org/wiki/9_(number)>,
        ///   <https://en.wikipedia.org/wiki/10_(number)>, <https://en.wikipedia.org/wiki/11_(number)>,
        ///   <https://en.wikipedia.org/wiki/12_(number)>, <https://en.wikipedia.org/wiki/13_(number)>,
        ///   <https://en.wikipedia.org/wiki/14_(number)>, <https://en.wikipedia.org/wiki/15_(number)>,
        ///   <https://en.wikipedia.org/wiki/16_(number)>, <https://en.wikipedia.org/wiki/17_(number)>,
        ///   <https://en.wikipedia.org/wiki/18_(number)>, <https://en.wikipedia.org/wiki/19_(number)>,
        ///   <https://en.wikipedia.org/wiki/20_(number)>, <https://en.wikipedia.org/wiki/21_(number)>,
        ///   <https://en.wikipedia.org/wiki/22_(number)>, <https://en.wikipedia.org/wiki/23_(number)>,
        ///   <https://en.wikipedia.org/wiki/24_(number)>, <https://en.wikipedia.org/wiki/25_(number)>,
        ///   <https://en.wikipedia.org/wiki/26_(number)>, <https://en.wikipedia.org/wiki/27_(number)>,
        ///   <https://en.wikipedia.org/wiki/28_(number)>, <https://en.wikipedia.org/wiki/29_(number)>,
        ///   <https://en.wikipedia.org/wiki/30_(number)>, <https://en.wikipedia.org/wiki/31_(number)>,
        ///   <https://en.wikipedia.org/wiki/32_(number)>, <https://en.wikipedia.org/wiki/33_(number)>,
        ///   <https://en.wikipedia.org/wiki/34_(number)>, <https://en.wikipedia.org/wiki/35_(number)>
        ///   and <https://en.wikipedia.org/wiki/36_(number)>.
        impl $ty {
            $($tt)*
        }
    };

    (items 0..=1) => {
        /// Base 0 (a.k.a. `NULLARY`).
        #[doc(alias("NULLARY"))]
        pub const P0: Self = Self::try_from_inner(0).unwrap();

        /// Base 1 (a.k.a. `UNARY`).
        #[doc(alias("UNARY"))]
        pub const P1: Self = Self::try_from_inner(1).unwrap();
    };

    (items 2..=36) => {
        /// Base 2 (a.k.a. `BINARY`, `DUAL`).
        #[doc(alias("BINARY", "DUAL"))]
        pub const P2: Self = Self::try_from_inner(2).unwrap();

        /// Base 3 (a.k.a. `TERNARY`, `TRINARY`).
        #[doc(alias("TERNARY", "TRINARY"))]
        pub const P3: Self = Self::try_from_inner(3).unwrap();

        /// Base 4 (a.k.a. `QUATERNARY`).
        #[doc(alias("QUATERNARY"))]
        pub const P4: Self = Self::try_from_inner(4).unwrap();

        /// Base 5 (a.k.a. `QUINARY`, `PENTAL`, `QUINTERNARY`).
        #[doc(alias("QUINARY", "PENTAL", "QUINTERNARY"))]
        pub const P5: Self = Self::try_from_inner(5).unwrap();

        /// Base 6 (a.k.a. `SENARY`, `SEXIMAL`, `HEXIMAL`).
        #[doc(alias("SENARY", "SEXIMAL", "HEXIMAL"))]
        pub const P6: Self = Self::try_from_inner(6).unwrap();

        /// Base 7 (a.k.a. `SEPTENARY`, `SEPTIMAL`).
        #[doc(alias("SEPTENARY", "SEPTIMAL"))]
        pub const P7: Self = Self::try_from_inner(7).unwrap();

        /// Base 8 (a.k.a. `OCTAL`, `OCTONAL`, `OCTONARY`, `OCTIMAL`).
        #[doc(alias("OCTAL", "OCTONAL", "OCTONARY", "OCTIMAL"))]
        pub const P8: Self = Self::try_from_inner(8).unwrap();

        /// Base 9 (a.k.a. `NONARY`, `NONAL`).
        #[doc(alias("NONARY", "NONAL"))]
        pub const P9: Self = Self::try_from_inner(9).unwrap();

        /// Base 10 (a.k.a. `DENARY`, `DECIMAL`, `BIQUINARY`).
        #[doc(alias("DENARY", "DECIMAL", "BIQUINARY"))]
        pub const P10: Self = Self::try_from_inner(10).unwrap();

        /// Base 11.
        #[doc(alias("UNDENARY", "UNDECIMAL", "UNODECIMAL", "UNIDECIMAL", "ELEVENARY"))]
        pub const P11: Self = Self::try_from_inner(11).unwrap();

        /// Base 12 (a.k.a. `DUODECIMAL`, `DOZENAL`, `DUODENARY`, `BISEXIMAL`).
        #[doc(alias("DUODECIMAL", "DOZENAL", "DUODENARY", "BISEXIMAL"))]
        pub const P12: Self = Self::try_from_inner(12).unwrap();

        /// Base 13 (a.k.a. `TREDECIMAL`, `TRIDECIMAL`, `TRIDENARY`, `TRISKADECIMAL`).
        #[doc(alias("TREDECIMAL", "TRIDECIMAL", "TRIDENARY", "TRISKADECIMAL"))]
        pub const P13: Self = Self::try_from_inner(13).unwrap();

        /// Base 14 (a.k.a. `TETRADECIMAL`, `QUATTUORDECIMAL`, `QUADRODECIMAL`, `QUADADECIMAL`, `BISEPTENARY`, `BISEPTIMAL`).
        #[doc(alias(
            "TETRADECIMAL",
            "QUATTUORDECIMAL",
            "QUADRODECIMAL",
            "QUADADECIMAL",
            "BISEPTENARY",
            "BISEPTIMAL",
        ))]
        pub const P14: Self = Self::try_from_inner(14).unwrap();

        /// Base 15 (a.k.a. `QUINDECIMAL`, `PENTADECIMAL`, `TRIQUINARY`).
        #[doc(alias("QUINDECIMAL", "PENTADECIMAL", "TRIQUINARY"))]
        pub const P15: Self = Self::try_from_inner(15).unwrap();

        /// Base 16 (a.k.a. `HEXADECIMAL`, `SEXADECIMAL`, `SEDECIMAL`).
        #[doc(alias("HEXADECIMAL", "SEXADECIMAL", "SEDECIMAL"))]
        pub const P16: Self = Self::try_from_inner(16).unwrap();

        /// Base 17 (a.k.a. `HEPTADECIMAL`, `SEPTENDECIMAL`, `SUBOPTIMAL`).
        #[doc(alias("HEPTADECIMAL", "SEPTENDECIMAL", "SUBOPTIMAL"))]
        pub const P17: Self = Self::try_from_inner(17).unwrap();

        /// Base 18 (a.k.a. `OCTADECIMAL`, `OCTODECIMAL`, `TRISEXIMAL`, `BINONARY`).
        #[doc(alias("OCTADECIMAL", "OCTODECIMAL", "TRISEXIMAL", "BINONARY"))]
        pub const P18: Self = Self::try_from_inner(18).unwrap();

        /// Base 19 (a.k.a. `ENNEADECIMAL`, `UNDEVICEMAL`, `NONADECIMAL`, `DECENNOVAL`, `UNTRISEXIMAL`).
        #[doc(alias("ENNEADECIMAL", "UNDEVICEMAL", "NONADECIMAL", "DECENNOVAL", "UNTRISEXIMAL"))]
        pub const P19: Self = Self::try_from_inner(19).unwrap();

        /// Base 20 (a.k.a. `VIGESIMAL`).
        #[doc(alias("VIGESIMAL"))]
        pub const P20: Self = Self::try_from_inner(20).unwrap();

        /// Base 21 (a.k.a. `UNVIGESIMAL`, `UNOVIGESIMAL`, `UNIVIGESIMAL`, `TRISEPTIMAL`).
        #[doc(alias("UNVIGESIMAL", "UNOVIGESIMAL", "UNIVIGESIMAL", "TRISEPTIMAL"))]
        pub const P21: Self = Self::try_from_inner(21).unwrap();

        /// Base 22 (a.k.a. `DUOVIGESIMAL`, `BIELEVENARY`).
        #[doc(alias("DUOVIGESIMAL", "BIELEVENARY"))]
        pub const P22: Self = Self::try_from_inner(22).unwrap();

        /// Base 23 (a.k.a. `TREVIGESIMAL`, `TRIVIGESIMAL`, `TRIOVIGESIMAL`, `UNBIELEVENARY`).
        #[doc(alias("TREVIGESIMAL", "TRIVIGESIMAL", "TRIOVIGESIMAL", "UNBIELEVENARY"))]
        pub const P23: Self = Self::try_from_inner(23).unwrap();

        /// Base 24 (a.k.a. `TETRAVIGESIMAL`, `QUADRAVIGESIMAL`, `QUADROVIGESIMAL`, `TETRASEXIMAL`).
        #[doc(alias("TETRAVIGESIMAL", "QUADRAVIGESIMAL", "QUADROVIGESIMAL", "TETRASEXIMAL"))]
        pub const P24: Self = Self::try_from_inner(24).unwrap();

        /// Base 25 (a.k.a. `PENTAVIGESIMAL`, `PENTAQUINARY`).
        #[doc(alias("PENTAVIGESIMAL", "PENTAQUINARY"))]
        pub const P25: Self = Self::try_from_inner(25).unwrap();

        /// Base 26 (a.k.a. `HEXAVIGESIMAL`, `SEXAVIGESIMAL`).
        #[doc(alias("HEXAVIGESIMAL", "SEXAVIGESIMAL"))]
        pub const P26: Self = Self::try_from_inner(26).unwrap();

        /// Base 27 (a.k.a. `SEPTEMVIGESIMAL`, `HEPTAVIGESIMAL`, `TRINONARY`).
        #[doc(alias("SEPTEMVIGESIMAL", "HEPTAVIGESIMAL", "TRINONARY"))]
        pub const P27: Self = Self::try_from_inner(27).unwrap();

        /// Base 28 (a.k.a. `OCTOVIGESIMAL`, `TETRASEPTIMAL`).
        #[doc(alias("OCTOVIGESIMAL", "TETRASEPTIMAL"))]
        pub const P28: Self = Self::try_from_inner(28).unwrap();

        /// Base 29 (a.k.a. `ENNEAVIGESIMAL`, `NOVOVIGESIMAL`, `NONAVIGESIMAL`, `UNTETRASEPTIMAL`).
        #[doc(alias("ENNEAVIGESIMAL", "NOVOVIGESIMAL", "NONAVIGESIMAL", "UNTETRASEPTIMAL"))]
        pub const P29: Self = Self::try_from_inner(29).unwrap();

        /// Base 30 (a.k.a. `TRIGESIMAL`, `PENTASEXIMAL`).
        #[doc(alias("TRIGESIMAL", "PENTASEXIMAL"))]
        pub const P30: Self = Self::try_from_inner(30).unwrap();

        /// Base 31 (a.k.a. `UNITRIGESIMAL`, `UNTRIGESIMAL`, `UNOTRIGESIMAL`, `UNPENTASEXIMAL`).
        #[doc(alias("UNITRIGESIMAL", "UNTRIGESIMAL", "UNOTRIGESIMAL", "UNPENTASEXIMAL"))]
        pub const P31: Self = Self::try_from_inner(31).unwrap();

        /// Base 32 (a.k.a. `DUOTRIGESIMAL`, `TETROCTAL`).
        #[doc(alias("DUOTRIGESIMAL", "TETROCTAL"))]
        pub const P32: Self = Self::try_from_inner(32).unwrap();

        /// Base 33 (a.k.a. `TRITRIGESIMAL`, `TRIELEVENARY`).
        #[doc(alias("TRITRIGESIMAL", "TRIELEVENARY"))]
        pub const P33: Self = Self::try_from_inner(33).unwrap();

        /// Base 34 (a.k.a. `TETRATRIGESIMAL`, `BISUBOPTIMAL`).
        #[doc(alias("TETRATRIGESIMAL", "BISUBOPTIMAL"))]
        pub const P34: Self = Self::try_from_inner(34).unwrap();

        /// Base 35 (a.k.a. `PENTATRIGESIMAL`, `PENTASEPTIMAL`).
        #[doc(alias("PENTATRIGESIMAL", "PENTASEPTIMAL"))]
        pub const P35: Self = Self::try_from_inner(35).unwrap();

        /// Base 36 (a.k.a. `HEXATRIGESIMAL`, `HEXATRIDECIMAL`, `SEXATRIGESIMAL`, `NIFTIMAL`).
        #[doc(alias("HEXATRIGESIMAL", "HEXATRIDECIMAL", "SEXATRIGESIMAL", "NIFTIMAL"))]
        pub const P36: Self = Self::try_from_inner(36).unwrap();
    };
}

impl_radix_aliases!(DecodeRadix is 2..=36);

impl_radix_aliases!(EncodeRadix is 0..=36);

impl DecodeRadix {
    /// Get the logarithm 2 of the value.
    #[rustfmt::skip]
    pub const fn log2(&self) -> f64 {
        // for i in 2..=36 { println!("{:?},", (i as f64).log2()) }
        [
            1.0, 1.584962500721156, 2.0, 2.321928094887362, 2.584962500721156, 2.807354922057604,
            3.0, 3.169925001442312, core::f64::consts::LOG2_10, 3.4594316186372973, 3.584962500721156,
            3.700439718141092, 3.807354922057604, 3.9068905956085187, 4.0, 4.087462841250339,
            4.169925001442312, 4.247927513443585, 4.321928094887363, 4.392317422778761,
            4.459431618637297, 4.523561956057013, 4.584962500721156, 4.643856189774724,
            4.700439718141092, 4.754887502163468, 4.807354922057604, 4.857980995127572,
            4.906890595608519, 4.954196310386875, 5.0, 5.044394119358453, 5.087462841250339,
            5.129283016944966, 5.169925001442312,
        ][self.as_inner() as usize - 2]
    }

    /// Return the number of digits for the maximum of `(2^bits) - 1` in this radix.
    // TODO make the results a dedicated type, u8 is 0..=255 this is 1..=161
    pub const fn digits(&self, bits: u8) -> u8 {
        // less than 1 bit will fit in any of base (since min is 2)
        if bits < Self::MIN.as_inner() {
            return 1;
        }

        /// Integers for which the exact value is calculated instead of the float approximation.
        type SimpleInt = usize; // u16 and u64 both pass tests (TODO benchmark)

        if self.as_inner() == 2 {
            bits
        } else if bits <= SimpleInt::BITS as u8 {
            // since the value is small enough, just get the number which is
            // `log_r(2^bits-1).floor() + 1`
            let max: SimpleInt = SimpleInt::MAX >> (SimpleInt::BITS as u8 - bits);
            (max.ilog(self.as_inner() as _)) as u8 + 1
        } else {
            // in larger bits (16 and above), log_r(2^bits) is good enough compared to the exact
            // log_r(2^bits-1).  Which approximates to `(bits / log2(radix)).ceil()`
            let digits_exact = (bits as f64) / self.log2();
            // HACK ceil is available in 1.90.0 and onwrads
            let ceil_addition = ((digits_exact as u8 as f64) != digits_exact) as u8;
            digits_exact as u8 + ceil_addition
        }
    }

    /// Create a table for the number of given bits.
    ///
    /// The returned table will have index 0 equal to the number of digits required for radix 2 (0 +
    /// 2), index 1 will equal to the number of digits required for radix 3 (1 + 2) and so forth.
    pub const fn digits_table(
        bits: u8,
    ) -> [u8; (Self::MAX.as_inner() - Self::MIN.as_inner()) as usize] {
        const { assert!(Self::MIN.as_inner() == 2 && Self::MAX.as_inner() == 36) };
        let mut arr = [0u8; 34]; // 0 and 1 are not radices (34 = 36 - 2 = max - min).

        let mut i = 0; // skip the first (binary) base
        while i < arr.len() {
            arr[i] = unsafe { Self::from_inner_unchecked(i as u8 + 2) }.digits(bits);
            i += 1;
        }

        arr
    }
}

/// Custom properties of a given IEEE-754-like float.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FloatContract {
    /// Whether the value can be negative (has a sign).
    pub signedness: bool,
    /// Explicit significand bits. The number of bits making the `e` in `2^e`.
    ///
    /// This is a simple `EXP_BITS` = [`Self::total_bits`] - [`Self::significand_bits`] - [`Self::signedness`];
    pub exp_bits: u16,
    /// The number of bits making the fraction part of the number.
    pub significand_bits: u16,
}

impl FloatContract {
    /// The contract for `f16` (Half-precision or binary16).
    pub const F16: Self = Self::from_exp_significand(true, 5, 10);

    /// The contract for the standard [`prim@f32`] (Single-precision or binary32).
    pub const F32: Self = Self::from_exp_significand(true, 8, 23);

    /// The contract for the standard [`prim@f64`] (Double-precision or binary64).
    pub const F64: Self = Self::from_exp_significand(true, 11, 52);

    /// The contract for `f128` (Quadruple-precision or binary128).
    pub const F128: Self = Self::from_exp_significand(true, 15, 112);

    /// The contract for `f256` (Quadruple-precision or binary256).
    pub const F256: Self = Self::from_exp_significand(true, 19, 236);

    /// Create a new value by the number of bits.
    pub const fn from_exp_significand(
        signedness: bool,
        exp_bits: u16,
        significand_bits: u16,
    ) -> Self {
        Self {
            signedness,
            exp_bits,
            significand_bits,
        }
    }

    /// Total number of bits that this type occupies if instanciated.
    ///
    /// This is bound to be in `0..=(1 + u16::MAX * 2)`.
    ///
    /// # Examples
    ///
    /// ```rust
    /// # use constrs::num::FloatContract;
    /// assert_eq!(FloatContract::from_exp_significand(false, 0, 0).total_bits(), 0);
    /// assert_eq!(
    ///     FloatContract::from_exp_significand(true, u16::MAX, u16::MAX).total_bits(),
    ///     (u16::MAX as u32) * 2 + 1,
    /// );
    /// ```
    pub const fn total_bits(&self) -> u32 {
        // never overflows as 2^16 * 2 + 1 < 2^32
        self.signedness as u32 + self.exp_bits as u32 + self.significand_bits as u32
    }
}

/// Create an ASCII character from a number (taken from [`char::from_digit`] without check).
///
/// See also [`digit`] for a radix aware version.
///
/// The given number is assumed to be valid and the radix is assumed to be the maximum (based on
/// [`char::from_digit`]) which is a radix of [36](EncodeRadix::P36) (largest digit of `z`).
///
/// If the promise is not kept, the value may overflow. While stable and not causing any
/// undefined behavior (it's safe), it is not intended to be used like this.
///
/// # Examples
///
/// ```rust
/// # use constrs::num::encode_digit_unchecked;
/// assert_eq!(encode_digit_unchecked(00), b'0');
/// assert_eq!(encode_digit_unchecked(09), b'9');
/// assert_eq!(encode_digit_unchecked(10), b'a');
/// assert_eq!(encode_digit_unchecked(15), b'f');
/// assert_eq!(encode_digit_unchecked(16), b'g');
/// assert_eq!(encode_digit_unchecked(35), b'z');
///
/// assert_eq!(encode_digit_unchecked(36), b'z' + 1); // invalid values
/// assert_eq!(encode_digit_unchecked(167), 254); // invalid values
/// assert_eq!(encode_digit_unchecked(168), 255); // invalid values
/// ```
///
/// ```rust,should_panic
/// # use constrs::num::encode_digit_unchecked;
/// encode_digit_unchecked(169); // panics with overflow while calculating 255+1 for u8
/// ```
pub const fn encode_digit_unchecked(v: u8) -> u8 {
    if v < 10 {
        return v + b'0';
    }
    (v - 10) + b'a'
}

/// Same as [`char::from_digit`] but gets and puts [`prim@u8`].
///
/// For a radix unaware version use [`encode_digit_unchecked`] if the radix surely does not panic.
///
/// ```rust
/// # use constrs::num::{EncodeRadix, encode_digit};
/// assert_eq!(encode_digit(0,  EncodeRadix::P0),  None); // to keep symmetry with char::from_digit
/// assert_eq!(encode_digit(0,  EncodeRadix::P1),  Some(b'0'));
/// assert_eq!(encode_digit(1,  EncodeRadix::P1),  None);
/// assert_eq!(encode_digit(0,  EncodeRadix::P36), Some(b'0'));
/// assert_eq!(encode_digit(35, EncodeRadix::P36), Some(b'z'));
/// ```
pub const fn encode_digit(v: u8, radix: EncodeRadix) -> Option<u8> {
    if v < radix.as_inner() {
        Some(encode_digit_unchecked(v))
    } else {
        None
    }
}

/// Calculate the minimum exponent in an IEEE-754-like float with given exponent bits.
///
/// This is equal to `-(2^{exp_bits - 1} - 2)` or <code>-([`max_exp`] - 1)</code> which
/// equals to <code>[MIN_EXP]-1</code> when the type is defined.
///
/// This is always negative. In IEEE-754, this is the exponent value of "all the exponent bits equal
/// to 0." [`exp`] of 0 or 1 will yield the same results.
///
/// [MIN_EXP]: f32::MIN_EXP
///
/// # Panics
///
/// If the given `exp_bits` are not in 2..=32 range.
///
/// ```rust,should_panic
/// # use constrs::num::min_exp;
/// min_exp(0);
/// ```
///
/// ```rust,should_panic
/// # use constrs::num::min_exp;
/// min_exp(1);
/// ```
///
/// ```rust,should_panic
/// # use constrs::num::min_exp;
/// min_exp(33);
/// ```
///
/// # Examples
///
/// ```rust
/// # use constrs::num::min_exp;
/// assert_eq!(min_exp(2), 0);
/// assert_eq!(min_exp(3), -2);
/// assert_eq!(min_exp(4), -6);
/// assert_eq!(min_exp(5), -14);      // f16
/// assert_eq!(min_exp(8), -126);     // f32
/// assert_eq!(min_exp(8), f32::MIN_EXP - 1);
/// assert_eq!(min_exp(8), 1 - i8::MAX as i32);
/// assert_eq!(min_exp(9), 1 - u8::MAX as i32);
/// assert_eq!(min_exp(11), -1022);   // f64
/// assert_eq!(min_exp(11), f64::MIN_EXP - 1);
/// assert_eq!(min_exp(15), -16382);  // f128
/// assert_eq!(min_exp(19), -262142); // f256
/// assert_eq!(min_exp(32), -2147483646);
/// assert_eq!(min_exp(32), 1 - i32::MAX);
/// ```
pub const fn min_exp(exp_bits: usize) -> i32 {
    let exp_bits @ 2..=32 = exp_bits else {
        panic!("exponent bits must be in 2..=32");
    };

    if exp_bits == 32 {
        return -(i32::MAX - 1);
    }
    // // 1 - 01...111
    // 1 - ((1 << (exp_bits - 1)) - 1)
    // -(2i32.pow((exp_bits - 1) as _) - 2)
    1 - i32::all_ones(exp_bits - 1)
}

/// Calculate the value of exponent in an IEEE-754-like float with given exponent and length
///
/// This is simply equal to -[`max_exp`] or -`bias + exp_value` if `exp_value` is not 0 or 1
/// (minimum) or `2^{exp_bits} - 1` (maximum of the given bit space).  Special case of `exp_value` 0
/// and 1 returns [`min_exp`] and `exp_value` of `2^{exp_bits} - 1` returns that same maximum
/// provided.
///
/// All this imply that the range of the output is from [`min_exp`] up to and including [`max_exp`]
/// and the value of all ones in a given `exp_bits` binary number (encoding dependent).
///
/// Note that `exp_value` is not a binary-encoded number. It's simply a collection of bits.
/// An unsigned integer is chosen not to infurate the shifting rules of signed integers in Rust.
///
/// # Panics
///
/// If the given value is larger than the number of exponent bits, or if the given `exp_bits` are
/// not in 2..=32 range.
///
/// ```rust,should_panic
/// # use constrs::num::exp;
/// exp(1, 0b10); // one bit exponent cannot have 0b10
/// ```
///
/// ```rust,should_panic
/// # use constrs::num::exp;
/// exp(0, 0);
/// ```
///
/// ```rust,should_panic
/// # use constrs::num::exp;
/// exp(1, 0b0);
/// ```
///
/// ```rust,should_panic
/// # use constrs::num::exp;
/// exp(33, 0b0_0000_0000_0000_0000_0000_0000_0000_0000);
/// ```
///
/// # Examples
///
/// ```rust
/// # use constrs::num::{exp, min_exp, max_exp, i32::all_ones};
/// assert_eq!(exp(5, 0b00000), min_exp(5));
/// assert_eq!(exp(5, 0b00000), -14);
/// assert_eq!(exp(5, 0b00001), min_exp(5));
/// assert_eq!(exp(5, 0b00001), -14);
/// assert_eq!(exp(5, 0b00010), -13);
/// assert_eq!(exp(5, 0b01101), -2);
/// assert_eq!(exp(5, 0b01110), -1);
/// assert_eq!(exp(5, 0b01111), 0);
/// assert_eq!(exp(5, 0b10000), 1);
/// assert_eq!(exp(5, 0b11001), 10);
/// assert_eq!(exp(5, 0b11110), 15);
/// assert_eq!(exp(5, 0b11110), max_exp(5));
///
/// assert_eq!(exp(5, 0b11111), 31); // technically not an exponent, shows Inf or NaN
/// assert_eq!(exp(5, 0b11111), 0b11111);
/// assert_eq!(exp(5, 0b11111), all_ones(5));
///
/// // NOTE the final pattern is not the "maximum numerical value" but rather "all ones."
/// assert_eq!(exp(32, 0xFFFF_FFFF), /* == */ all_ones(32));
/// assert_ne!(exp(32, 0xFFFF_FFFF), /* != */ i32::MAX); // evidently, all ones of i32 isn't its max
/// assert_eq!(exp(32, 0xFFFF_FFFF), /* == */ -1);       // in a signed integer is actually -1
/// ```
pub const fn exp(exp_bits: usize, exp_value: u32) -> i32 {
    let exp_bits @ 2..=32 = exp_bits else {
        panic!("exponent bits must be in 2..=32");
    };

    if exp_value < 2 {
        return min_exp(exp_bits); // basically exp_value = 1 and continue;
    }
    let all_ones = u32::all_ones(exp_bits);

    if exp_value > all_ones {
        panic!("exponent value is larger than the maximum of exponent bits");
    }

    let all_ones = u32::cast_signed(all_ones);
    let exp_value = u32::cast_signed(exp_value);

    if exp_value == all_ones {
        all_ones
    } else {
        // (all_ones >> 1) is exactly as [`max_exp`] function
        -(all_ones >> 1) + (exp_value & all_ones)
    }
}

/// Calculate the maximum exponent in an IEEE-754-like float with given exponent bits.
///
/// This is equal to `2^{EXP_BITS - 1} - 1` (`111...10 - 01...111` in binary for a maximum of
/// `EXP_BITS - 1`) which equals to [`MAX_EXP`] minus one when the type is defined in Rust. This is
/// also commonly referred to as the "bias." This is equal to an input of `111...10` pattern to
/// [`exp`].
///
/// This is always positive but return [`prim@i32`] to mirror [`min_exp`].
///
/// [`MAX_EXP`]: f32::MAX_EXP
///
/// # Panics
///
/// If the given `exp_bits` are not in 2..=32 range.
///
/// ```rust,should_panic
/// # use constrs::num::max_exp;
/// max_exp(0);
/// ```
///
/// ```rust,should_panic
/// # use constrs::num::max_exp;
/// max_exp(1);
/// ```
///
/// ```rust,should_panic
/// # use constrs::num::max_exp;
/// max_exp(33);
/// ```
///
/// # Examples
///
/// ```rust
/// # use constrs::num::max_exp;
/// assert_eq!(max_exp(2), 1);
/// assert_eq!(max_exp(3), 3);
/// assert_eq!(max_exp(4), 7);
/// assert_eq!(max_exp(5), 15);      // f16
/// assert_eq!(max_exp(8), 127);     // f32
/// assert_eq!(max_exp(8), i8::MAX as _);
/// assert_eq!(max_exp(8), f32::MAX_EXP - 1);
/// assert_eq!(max_exp(9), u8::MAX as _);
/// assert_eq!(max_exp(11), 1023);   // f64
/// assert_eq!(max_exp(11), f64::MAX_EXP - 1);
/// assert_eq!(max_exp(15), 16383);  // f128
/// assert_eq!(max_exp(16), i16::MAX as _);
/// assert_eq!(max_exp(17), u16::MAX as _);
/// assert_eq!(max_exp(19), 262143); // f256
/// assert_eq!(max_exp(32), i32::MAX);
/// ```
#[doc(alias("exp_bias"))]
pub const fn max_exp(exp_bits: usize) -> i32 {
    let exp_bits @ 2..=32 = exp_bits else {
        panic!("exponent bits must be in 2..=32");
    };
    i32::all_ones(exp_bits - 1)
}

/// Same as [`char::to_digit`] but gets and puts [`prim@u8`].
pub const fn digit(c: u8, radix: DecodeRadix) -> Option<u8> {
    // source taken from [`char::to_digit`]
    let radix = radix.as_inner();
    let value = if c > b'9' && radix > 10 {
        (c.wrapping_sub(b'A') & !0x20) + 10
    } else {
        c.wrapping_sub(b'0')
    };
    if value < radix { Some(value) } else { None }
}

/// [`char::to_digit`] without any of its checks.
///
/// This does not panic for many values, much like [`encode_digit_unchecked`]. Use only when sure
/// the value is valid. If not, use [`digit`].
pub const fn digit_unchecked(c: u8) -> u8 {
    if c > b'9' {
        (c.wrapping_sub(b'A') & !0x20) + 10
    } else {
        c.wrapping_sub(b'0')
    }
}

/// Return the length of the initial sequence of [`digit`]s.
///
/// # Examples
///
/// ```rust
/// # use constrs::num::{DecodeRadix, prefix_len};
/// let r = DecodeRadix::P10;
/// assert_eq!(prefix_len(b"",     r), 0);
/// assert_eq!(prefix_len(b"0",    r), 1);
/// assert_eq!(prefix_len(b"00",   r), 2);
/// assert_eq!(prefix_len(b"10",   r), 2);
/// assert_eq!(prefix_len(b"10A",  r), 2);
/// assert_eq!(prefix_len(b"010",  r), 3);
/// assert_eq!(prefix_len(b"010A", r), 3);
/// assert_eq!(prefix_len(b"999999999999999999999999999999", r), 30);
/// ```
pub const fn prefix_len(s: &[u8], radix: DecodeRadix) -> usize {
    slice::prefix_matching_len!(s, |c| digit(*c, radix).is_some())
}

/// Return the length of the initial sequence of ASCII `'0'`.
pub const fn zero_prefix_len(s: &[u8]) -> usize {
    slice::prefix_matching_len!(s, |c| *c == b'0')
}

/// Return the end of the leading zeros and the end of the valid digits.
///
/// This implies that if both indices show the same number, the results is either empty/unparsed (in
/// case of `(0, 0)`) or entirely made of zeros.
///
/// If all the digits are required to be valid (`s.len() == result.1`), use [`span`].
///
/// # Examples
///
/// ```rust
/// # use constrs::num::{DecodeRadix, prefix_span};
/// let r = DecodeRadix::P10;
/// assert_eq!(prefix_span(b"a",    r), (0, 0));
/// assert_eq!(prefix_span(b"",     r), (0, 0));
/// assert_eq!(prefix_span(b"0",    r), (1, 1));
/// assert_eq!(prefix_span(b"00",   r), (2, 2));
/// assert_eq!(prefix_span(b"10",   r), (0, 2));
/// assert_eq!(prefix_span(b"10A",  r), (0, 2));
/// assert_eq!(prefix_span(b"010",  r), (1, 3));
/// assert_eq!(prefix_span(b"010A", r), (1, 3));
/// assert_eq!(prefix_span(b"999999999", r), (0, 9));
/// ```
pub const fn prefix_span(s: &[u8], radix: DecodeRadix) -> (usize, usize) {
    let zeros = zero_prefix_len(s);
    let non_zeros = prefix_len(i!(s[zeros..]), radix);
    (zeros, zeros + non_zeros)
}

/// Return the end of the leading zeros only if the digits are all valid.
///
/// If the string needs not to be valid until the very end and the prefix is the concern, use
/// [`prefix_span`].
///
/// ```rust
/// # use constrs::num::{DecodeRadix, span};
/// let r = DecodeRadix::P10;
/// assert_eq!(span(b"a",    r), None);
/// assert_eq!(span(b"",     r), Some(0));
/// assert_eq!(span(b"0",    r), Some(1));
/// assert_eq!(span(b"00",   r), Some(2));
/// assert_eq!(span(b"10",   r), Some(0));
/// assert_eq!(span(b"10A",  r), None);
/// assert_eq!(span(b"010",  r), Some(1));
/// assert_eq!(span(b"010A", r), None);
/// assert_eq!(span(b"999999999", r), Some(0));
/// ```
pub const fn span(s: &[u8], radix: DecodeRadix) -> Option<usize> {
    let (zeros, len) = prefix_span(s, radix);
    if s.len() != len {
        return None;
    }
    Some(zeros)
}

/// Return the length of the initial sequence of [`digit`]s with a non-zero value.
///
/// # Examples
///
/// ```rust
/// # use constrs::num::{DecodeRadix, non_zero_prefix_len};
/// let r = DecodeRadix::P10;
/// assert_eq!(non_zero_prefix_len(b"",     r), 0);
/// assert_eq!(non_zero_prefix_len(b"0",    r), 0);
/// assert_eq!(non_zero_prefix_len(b"00",   r), 0);
/// assert_eq!(non_zero_prefix_len(b"10",   r), 2);
/// assert_eq!(non_zero_prefix_len(b"10A",  r), 2);
/// assert_eq!(non_zero_prefix_len(b"010",  r), 3);
/// assert_eq!(non_zero_prefix_len(b"010A", r), 3);
/// assert_eq!(non_zero_prefix_len(b"999999999999999999999999999999", r), 30);
/// ```
pub const fn non_zero_prefix_len(s: &[u8], radix: DecodeRadix) -> usize {
    let (start, end) = prefix_span(s, radix);
    if start == end {
        return 0;
    }
    end
}

/// Decode the first [`digit`] at the start of the string.
///
/// # Examples
///
/// ```rust
/// # use constrs::num::{DecodeRadix, digit_prefix};
/// let r = DecodeRadix::P16;
/// assert_eq!(digit_prefix(b"0rest", r), Some(0x0));
/// assert_eq!(digit_prefix(b"9rest", r), Some(0x9));
/// assert_eq!(digit_prefix(b"arest", r), Some(0xA));
/// assert_eq!(digit_prefix(b"Aaaaa", r), Some(0xA));
/// assert_eq!(digit_prefix(b"fbbbb", r), Some(0xF));
/// assert_eq!(digit_prefix(b"Fcccc", r), Some(0xF));
/// assert_eq!(digit_prefix(b"gdddd", r), None);
/// assert_eq!(digit_prefix(b"Geeee", r), None);
/// assert_eq!(digit_prefix(b"",      r), None); // empty string
/// assert_eq!(digit_prefix(b"\0",    r), None); // NUL
/// ```
pub const fn digit_prefix(s: &[u8], radix: DecodeRadix) -> Option<u8> {
    if s.is_empty() {
        return None;
    }
    digit(s[0], radix)
}

/// Return the number of [`digit`]s to decode for `ux::MAX` in a given radix.
///
/// This uses a table of radix:
///
/// The starting element shows the number of digits for radix 3. The last shows `n + 3 - 1`th
/// radix. The rest of the radices (`(n + 3)..=36`) will have one less than the last element.
///
/// The general formula for each is `MAX.ilog(RADIX) + 1`. Each table (e.g. [`u8`]) is the `(i +
/// 1) / 2` of the `i`th element of the next one (i.e. [`u32`]) so that's another relation to
/// optimize for.  Return the type of input for `digits_u*` functions given the name.
macro_rules! fn_digits {
    ($ty:ident) => {
        pub(crate) const TABLE: &[RadixDigits] =
            &match RadixDigits::convert_inner_array(DecodeRadix::digits_table($ty::BITS as _)) {
                Ok(v) => v,
                Err(_) => panic!("invalid table (unreachable)"),
            };

        // impl RadixDigits {
        //     /// Convert a given radix to the number of digits associated with the maximum value.
        //     pub const fn from_radix(radix: DecodeRadix) -> Self {
        //         TABLE[radix.as_inner() as usize - 2] // tables do not contain the first 2 values
        //     }
        // }

        /// Return the number of [`digit`]s to decode for the maximum of the input type.
        ///
        /// # Panics
        ///
        /// If the radix is smaller than 2 or larger than 36 as in [`digit`].
        pub const fn digits(radix: DecodeRadix) -> RadixDigits {
            // RadixDigits::from_radix(radix)
            TABLE[radix.as_inner() as usize - 2] // tables do not contain the first 2 values
        }
    };
}

/// Parse a positive number at the start of the given string in the given radix.
///
/// Given a last expression, that will be the maximum number of characters checked. If the maximum
/// is beyond the length of the string, this may panic.
// TODO export
macro_rules! prefix {
    ($ty:ty, $s:expr, $radix:expr $(, $len:expr)? $(,)?) => {{
        let mut total_value: $ty = 0;
        let mut i = 0;
        while i < prefix!(_len: $($len)?, $s) {
            let Some(digit) = digit($s[i], $radix) else {
                break;
            };

            // the following equals `total_value = total_value * radix + digit_value;`
            let new_total_value = match total_value.checked_mul($radix.as_inner() as $ty) {
                Some(v) => v,
                None => break,
            };
            match new_total_value.checked_add(digit as $ty) {
                Some(v) => total_value = v,
                None => break,
            }

            i += 1;
        }

        (total_value, i)
    }};
    (_len: , $s:expr) => { $s.len() };
    (_len: $len:expr, $s:expr) => { $len };
}

/// Parse a positive number at the start of the given string in the given radix with a minimum len.
macro_rules! exact_prefix {
    ($ty:ty, $s:expr, $radix:expr, $len:expr $(,)?) => {{
        if $s.len() < $len {
            return None;
        }
        let (v, len) = prefix!($ty, $s, $radix, $len);
        if $len != len {
            return None;
        }
        Some(v)
    }};
}

/// Parse a positive number at the start of the given string in the given radix with the exact len.
macro_rules! exact {
    ($ty:ty, $s:expr, $radix:expr, $len:expr $(,)?) => {{
        if $s.len() != $len {
            return None;
        }
        decode!($s, $radix)
    }};
}

/// Parse a positive number.
// TODO export
macro_rules! decode {
    ($s:expr, $radix:expr $(,)?) => {{
        match prefix($s, $radix) {
            (value, len @ 1..) if len == $s.len() => Some(value),
            _ => None,
        }
    }};
}

/// Impl functions like [`mod@u8`] for other types.
macro_rules! decode_fns {
    ($ty:ident) => {
        /// Decode [`digit`]s if the whole number is equal or below the maximum.
        ///
        /// This will fail if all the given string is not a valid number. If only the prefix  is
        /// needed, try [`prefix`].
        ///
        /// See [`u8::decode`] for examples.
        pub const fn decode(s: &[u8], radix: DecodeRadix) -> Option<$ty> {
            decode!(s, radix)
        }

        /// Decode [`digit`]s only if the length of the string is exactly as given (see [`decode`]).
        pub const fn exact(s: &[u8], radix: DecodeRadix, len: usize) -> Option<$ty> {
            exact!($ty, s, radix, len)
        }

        /// Decode as many [`digit`]s while they are below or equal the maximum.
        ///
        /// This doesn't check anything as soon as the number goes invalid (too large or
        /// unparsable), if the
        /// input is required to be totally valid use [`decode`].
        ///
        /// See [`u8::prefix`] for examples.
        pub const fn prefix(s: &[u8], radix: DecodeRadix) -> ($ty, usize) {
            prefix!($ty, s, radix)
        }

        /// Decode [`digit`]s only if the size of the string is at least as given (see [`decode`]).
        pub const fn exact_prefix(s: &[u8], radix: DecodeRadix, len: usize) -> Option<$ty> {
            exact_prefix!($ty, s, radix, len)
        }

        /// Decode [`digit`]s if the whole string has the same digits as the maximum.
        ///
        /// This will fail if all the given string is not a valid number. If only the prefix
        /// is needed, try [`strict_prefix`].
        ///
        /// See [`u8::strict`] for examples.
        pub const fn strict(s: &[u8], radix: DecodeRadix) -> Option<$ty> {
            exact(s, radix, digits(radix) as usize)
        }

        /// Decode [`digit`]s equal to the number of digits of the maximum from the start.
        ///
        /// This doesn't check anything as soon as the number goes invalid (too large or
        /// unparsable), if the input is required to be totally valid use [`strict`].
        ///
        /// See [`u8::strict_prefix`] for examples.
        pub const fn strict_prefix(s: &[u8], radix: DecodeRadix) -> Option<$ty> {
            exact_prefix(s, radix, digits(radix) as usize)
        }
    };
}

/// Impl `le_prefix` and `be_prefix` endianness functions for given types.
// TODO add *e_postfix, *e_range, *e_range_inclusive
macro_rules! endian_fns {
    ($ty:ty) => {
        #[doc = concat!("Run [`", stringify!($ty), "::from_le_bytes`] on the start of the string.")]
        ///
        /// This ignores beyond the number of bytes required to form the number, if the length must
        /// match the exact number of bytes (a "residue" must not exist), just use the standard
        /// function.
        pub const fn le_prefix(s: &[u8]) -> Option<$ty> {
            let Some((raw, _)) = s.split_first_chunk() else {
                return None;
            };
            Some(<$ty>::from_le_bytes(*raw))
        }

        #[doc = concat!("Run [`", stringify!($ty), "::from_be_bytes`] on the start of the string.")]
        ///
        /// This ignores beyond the number of bytes required to form the number, if the length must
        /// match the exact number of bytes (a "residue" must not exist), just use the standard
        /// function.
        pub const fn be_prefix(s: &[u8]) -> Option<$ty> {
            let Some((raw, _)) = s.split_first_chunk() else {
                return None;
            };
            Some(<$ty>::from_be_bytes(*raw))
        }

        #[doc = concat!("Run [`", stringify!($ty), "::from_le_bytes`] on the end of the string.")]
        ///
        /// This ignores beyond the number of bytes required to form the number, if the length must
        /// match the exact number of bytes (a "residue" must not exist), just use the standard
        /// function.
        pub const fn le_postfix(s: &[u8]) -> Option<$ty> {
            let Some((_, raw)) = s.split_last_chunk() else {
                return None;
            };
            Some(<$ty>::from_le_bytes(*raw))
        }

        #[doc = concat!("Run [`", stringify!($ty), "::from_be_bytes`] on the end of the string.")]
        ///
        /// This ignores beyond the number of bytes required to form the number, if the length must
        /// match the exact number of bytes (a "residue" must not exist), just use the standard
        /// function.
        pub const fn be_postfix(s: &[u8]) -> Option<$ty> {
            let Some((_, raw)) = s.split_last_chunk() else {
                return None;
            };
            Some(<$ty>::from_be_bytes(*raw))
        }

        #[doc = concat!("Run [`", stringify!($ty), "::from_le_bytes`] on the given index.")]
        ///
        /// This ignores beyond the number of bytes required to form the number, if the length must
        /// match the exact number of bytes (a "residue" must not exist), just use the standard
        /// function.
        ///
        /// If the number of bytes is not enough after index, will return [`None`].
        pub const fn le_at(s: &[u8], index: usize) -> Option<$ty> {
            let Some(raw) = slice::split_at_chunk(s, index) else {
                return None;
            };
            Some(<$ty>::from_le_bytes(*raw))
        }

        #[doc = concat!("Run [`", stringify!($ty), "::from_be_bytes`] on the given index.")]
        ///
        /// This ignores beyond the number of bytes required to form the number, if the length must
        /// match the exact number of bytes (a "residue" must not exist), just use the standard
        /// function.
        ///
        /// If the number of bytes is not enough after index, will return [`None`].
        pub const fn be_at(s: &[u8], index: usize) -> Option<$ty> {
            let Some(raw) = slice::split_at_chunk(s, index) else {
                return None;
            };
            Some(<$ty>::from_be_bytes(*raw))
        }
    };
}

/// Impl `min` and `max` functions for given types.
macro_rules! cmp_fns {
    ($ty:ty) => {
        /// Run [`core::cmp::Ord::max`] in the const context.
        pub const fn max(a: $ty, b: $ty) -> $ty {
            if a < b { b } else { a }
        }

        /// Run [`core::cmp::Ord::min`] in the const context.
        pub const fn min(a: $ty, b: $ty) -> $ty {
            if a < b { a } else { b }
        }
    };
}

macro_rules! decode_at_fns {
    ($ty:ty) => {
        /// [`decode`] with a given offset (`start`).
        ///
        /// This is equal to a `split_at(start).1` before calling [`decode`].
        pub const fn at(s: &[u8], radix: DecodeRadix, start: usize) -> Option<$ty> {
            decode(decode_at_fns!(s, start, radix, None), radix)
        }

        /// Decode as in [`prefix`] with a given offset (`start`).
        ///
        /// This is equal to a `split_at(start).1` before calling [`prefix`].
        pub const fn prefix_at(s: &[u8], radix: DecodeRadix, start: usize) -> ($ty, usize) {
            prefix(decode_at_fns!(s, start, radix, (0, 0)), radix)
        }

        /// Decode as in [`exact_prefix`] with a given offset (`start`).
        ///
        /// This is equal to a `split_at(start).1` before calling [`exact_prefix`].
        pub const fn exact_prefix_at(
            s: &[u8],
            radix: DecodeRadix,
            start: usize,
            len: usize,
        ) -> Option<$ty> {
            exact_prefix(decode_at_fns!(s, start, radix, None), radix, len)
        }

        /// Decode as in [`exact`] with a given offset (`start`).
        ///
        /// This is equal to a `split_at(start).1` before calling [`exact`].
        pub const fn exact_at(
            s: &[u8],
            radix: DecodeRadix,
            start: usize,
            len: usize,
        ) -> Option<$ty> {
            exact(decode_at_fns!(s, start, radix, None), radix, len)
        }

        /// Decode as in [`strict_prefix`] with a given offset (`start`).
        ///
        /// This is equal to a `split_at(start).1` before calling [`strict_prefix`].
        pub const fn strict_prefix_at(s: &[u8], radix: DecodeRadix, start: usize) -> Option<$ty> {
            strict_prefix(decode_at_fns!(s, start, radix, None), radix)
        }

        /// Decode as in [`strict`] with a given offset (`start`).
        ///
        /// This is equal to a `split_at(start).1` before calling [`strict`].
        pub const fn strict_at(s: &[u8], radix: DecodeRadix, start: usize) -> Option<$ty> {
            strict(decode_at_fns!(s, start, radix, None), radix)
        }
    };
    ($s:expr, $start:expr, $radix:expr, $failure:expr) => {{
        let Some((_, s)) = $s.split_at_checked($start) else {
            return $failure;
        };
        s
    }};
}

macro_rules! signed_int_impls {
    ($ty:ty, $unsigned:tt) => {
        /// The unsigned version.
        pub type UInt = $unsigned;

        /// The signed version (this type).
        pub type Int = $ty;

        /// Convert this to the other sign (same as `cast_unsigned` in 1.87).
        pub const fn cast_unsigned(v: $ty) -> $unsigned {
            // SAFETY: same layout and all valid values.
            #[allow(unknown_lints)]
            #[allow(unnecessary_transmutes)]
            unsafe {
                core::mem::transmute::<$ty, $unsigned>(v)
            }
        }

        /// Return the number of bits equal to one (panics if input is larger than its length).
        pub const fn all_ones(bits: usize) -> $ty {
            const BITS: usize = <$ty>::BITS as usize;
            if bits > BITS {
                panic!("the number of bits does not fit in the type");
            }
            // there are clever tricks that make a non-overflowing with creating a mask and wrapping
            // shift then ORing or other C-style snippets but unless proven better, this style is
            // more readable.
            let value: UInt = if bits == BITS {
                UInt::MAX
            } else {
                (1 << bits) - 1
            };
            $unsigned::cast_signed(value)
        }
    };
}

macro_rules! unsigned_int_impls {
    ($ty:ty, $signed:ty) => {
        /// The signed version.
        pub type Int = $signed;

        /// The unsigned version (this type).
        pub type UInt = $ty;

        /// Convert this to the other sign (same as `cast_signed` in 1.87).
        pub const fn cast_signed(v: $ty) -> Int {
            // SAFETY: same layout and all valid values.
            #[allow(unknown_lints)]
            #[allow(unnecessary_transmutes)]
            unsafe {
                core::mem::transmute::<$ty, Int>(v)
            }
        }

        /// Return the number of bits equal to one (panics if input is larger than its length).
        pub const fn all_ones(bits: usize) -> $ty {
            const BITS: usize = <$ty>::BITS as usize;
            if bits > BITS {
                panic!("the number of bits does not fit in the type");
            }
            if bits == BITS {
                <$ty>::MAX
            } else {
                (1 << bits) - 1
            }
        }
    };
}

/// Helpers for [`prim@u8`].
pub mod u8 {
    use super::*;

    unsigned_int_impls!(u8, i8);

    /// Holds radices and values for radix `2..=15`.
    const ENCODE_TABLES: &[&[u8]] = &[
        &[128, 64, 32, 16, 8, 4, 2, 1],
        &[243, 81, 27, 9, 3, 1],
        &[64, 16, 4, 1],
        &[125, 25, 5, 1],
        &[216, 36, 6, 1],
        &[49, 7, 1],
        &[64, 8, 1],
        &[81, 9, 1],
        &[100, 10, 1],
        &[121, 11, 1],
        &[144, 12, 1],
        &[169, 13, 1],
        &[196, 14, 1],
        &[225, 15, 1],
    ];

    /// The code for encoding bytes. See [`encode`] and [`encode_strict`].
    macro_rules! encode_u8 {
        ($value:ident, $radix:ident, $buf:ident, $print_leading_zeros:tt) => {{
            let radix = $radix.as_inner() as u8;
            let buf_len = match radix {
                0 => 0, // NOTE before value == 0
                _ if !$print_leading_zeros && $value == 0 => {
                    $buf[0] = b'0';
                    1
                }
                1 => {
                    let end = encode_u8!(if $print_leading_zeros {
                        256
                    } else {
                        $value as usize + 1
                    });

                    slice::fill_copy(i!(mut $buf[..end]), b'0');
                    end
                }
                2..16 => {
                    let mut buf_i = 0;
                    let mut print_zeros = $print_leading_zeros;

                    let mut table_i = 0;
                    let table = ENCODE_TABLES[(radix - 2) as usize];
                    while table_i < table.len() {
                        let digit_value = table[table_i];
                        let count = $value / digit_value;
                        $value %= digit_value;
                        if print_zeros || count != 0 {
                            $buf[buf_i] = encode_digit_unchecked(count);
                            buf_i += 1;
                            print_zeros = true;
                        }
                        table_i += 1;
                    }
                    buf_i
                }
                16.. => {
                    // if radix 16 or larger, 2 digits at max
                    let count = $value / radix;
                    $value %= radix;
                    if $print_leading_zeros || count != 0 {
                        $buf[0] = encode_digit_unchecked(count);
                        $buf[1] = encode_digit_unchecked($value);
                        2
                    } else {
                        $buf[0] = encode_digit_unchecked($value);
                        1
                    }
                }
            };

            unsafe { core::str::from_utf8_unchecked($buf.split_at(buf_len).0) }
        }};

        (if true { $e:expr } else { $_:expr }) => {
            $e
        };

        (if false { $_:expr } else { $e:expr }) => {
            $e
        };

        (if $tt:tt { $_:expr } else { $e:expr }) => {
            compile_error!("invalid macro input given: either give `true` or `false`");
        };
    }

    /// Encode a byte with leading zeros.
    ///
    /// # Panics
    ///
    /// The same as [`digit`]: "Panics if given a radix larger than 36."
    ///
    /// Also, if the buffer cannot fit the value, it will panic.
    ///
    /// The minimum length of buffer for each radix `R` equates the following:
    ///
    /// - `R=0`: 0 (no-op)
    /// - `R=1`: 256 (always prints 256 zeros)
    /// - `R=2`: 8
    /// - `R=3`: 6
    /// - `R` in `4..=6`: 4
    /// - `R` in `7..=15`: 3
    /// - `R` in `16..=36`: 2
    ///
    /// # Examples
    ///
    /// ```rust
    /// # use constrs::num::{EncodeRadix, u8::encode_strict};
    /// fn assert_eq(value: u8, radix: EncodeRadix, result: &str) {
    ///     let mut buf = [0u8; 256];
    ///     assert_eq!(encode_strict(value, radix, &mut buf), result);
    /// }
    ///
    /// assert_eq(000, EncodeRadix::P0, "");
    /// assert_eq(000, EncodeRadix::P1, &"0".repeat(256));
    /// assert_eq(001, EncodeRadix::P1, &"0".repeat(256));
    /// assert_eq(255, EncodeRadix::P1, &"0".repeat(256));
    /// assert_eq(000, EncodeRadix::P2, "00000000");
    /// assert_eq(002, EncodeRadix::P2, "00000010");
    /// assert_eq(000, EncodeRadix::P3, "000000");
    /// assert_eq(000, EncodeRadix::P4, "0000");
    /// assert_eq(000, EncodeRadix::P6, "0000");
    /// assert_eq(000, EncodeRadix::P7, "000");
    /// assert_eq(000, EncodeRadix::P8, "000");
    /// assert_eq(000, EncodeRadix::P9, "000");
    /// assert_eq(000, EncodeRadix::P10, "000");
    /// assert_eq(000, EncodeRadix::P15, "000");
    /// assert_eq(000, EncodeRadix::P16, "00");
    /// assert_eq(001, EncodeRadix::P16, "01");
    /// assert_eq(127, EncodeRadix::P16, "7f");
    /// ```
    pub const fn encode_strict(mut value: u8, radix: EncodeRadix, buf: &mut [u8]) -> &str {
        // alternatively can print leading zeros based on comparisons with the ENCODE_TABLES and
        // then call encode_u8. This was the previous behavior which was removed since this is
        // simpler.
        encode_u8!(value, radix, buf, true)
    }

    /// Encode a value as a byte (multidigit) at the start of the given buffer.
    ///
    /// # Panics
    ///
    /// The same as [`digit`]: "Panics if given a radix larger than 36."
    ///
    /// Also, if the buffer cannot fit the value, it will panic.
    ///
    /// The minimum length for the buffer is always 1, except when the radix is 0 which is a no-op.
    /// The maximum is the buffer size given in [`encode_strict`] minimum.
    ///
    /// # Examples
    ///
    /// ```rust
    /// # use constrs::num::{EncodeRadix, u8::encode};
    /// fn assert_eq(value: u8, radix: EncodeRadix, result: &str) {
    ///     let mut buf = [0u8; 256];
    ///     assert_eq!(encode(value, radix, &mut buf), result);
    /// }
    ///
    /// assert_eq(0, EncodeRadix::P0, "");
    /// assert_eq(0, EncodeRadix::P1, "0");
    /// assert_eq(1, EncodeRadix::P1, "00");
    /// assert_eq(0, EncodeRadix::P2, "0");
    /// assert_eq(2, EncodeRadix::P2, "10");
    /// assert_eq(127, EncodeRadix::P16, "7f");
    /// ```
    pub const fn encode(mut value: u8, radix: EncodeRadix, buf: &mut [u8]) -> &str {
        encode_u8!(value, radix, buf, false)
    }

    /// Decode as many [`digit`]s while smaller than the maximum, at the start of the text.
    ///
    /// This include leading zeros.
    ///
    /// # Example
    ///
    /// ```rust
    /// # use constrs::num::{DecodeRadix, u8::prefix};
    /// let dec = DecodeRadix::P10;
    /// let hex = DecodeRadix::P16;
    /// assert_eq!(prefix(b"",      dec), (000, 0));
    /// assert_eq!(prefix(b"0",     dec), (000, 1));
    /// assert_eq!(prefix(b"1",     dec), (001, 1));
    /// assert_eq!(prefix(b"10",    dec), (010, 2));
    /// assert_eq!(prefix(b"000",   dec), (000, 3));
    /// assert_eq!(prefix(b"001",   dec), (001, 3));
    /// assert_eq!(prefix(b"009",   dec), (009, 3));
    /// assert_eq!(prefix(b"010",   dec), (010, 3));
    /// assert_eq!(prefix(b"01F",   dec), (001, 2));
    /// assert_eq!(prefix(b"01F",   hex), (031, 3));
    /// assert_eq!(prefix(b"127",   dec), (127, 3));
    /// assert_eq!(prefix(b"254",   dec), (254, 3));
    /// assert_eq!(prefix(b"255",   dec), (255, 3));
    /// assert_eq!(prefix(b"256",   dec), (025, 2));
    /// assert_eq!(prefix(b"1000",  dec), (100, 3));
    /// assert_eq!(prefix(b"01000", dec), (100, 4));
    /// assert_eq!(prefix(b"\0",    dec), (000, 0)); // NUL
    /// assert_eq!(prefix(b"0x0A",  dec), (000, 1));
    /// assert_eq!(prefix(b"0x0A",  dec), (000, 1));
    /// assert_eq!(prefix(b"%0A",   dec), (000, 0));
    /// ```
    pub const fn prefix(s: &[u8], radix: DecodeRadix) -> (u8, usize) {
        prefix!(u8, s, radix)
    }

    /// Decode [`digit`]s only if the size of the string is at least as given (see [`decode`]).
    ///
    /// # Examples
    ///
    /// ```rust
    /// # use constrs::num::{DecodeRadix, u8::exact_prefix};
    /// let dec = DecodeRadix::P10;
    /// let hex = DecodeRadix::P16;
    /// assert_eq!(exact_prefix(b"",      dec, 2), None); // less than 2 digits
    /// assert_eq!(exact_prefix(b"0",     dec, 2), None); // less than 2 digits
    /// assert_eq!(exact_prefix(b"1",     dec, 2), None); // less than 2 digits
    /// assert_eq!(exact_prefix(b"1a",    dec, 2), None); // less than 2 valid digits
    /// assert_eq!(exact_prefix(b"000",   dec, 2), Some(00));
    /// assert_eq!(exact_prefix(b"001",   dec, 2), Some(00));
    /// assert_eq!(exact_prefix(b"009",   dec, 2), Some(00));
    /// assert_eq!(exact_prefix(b"010",   dec, 2), Some(01));
    /// assert_eq!(exact_prefix(b"01F",   dec, 2), Some(01));
    /// assert_eq!(exact_prefix(b"01F",   hex, 2), Some(01));
    /// assert_eq!(exact_prefix(b"127",   dec, 2), Some(12));
    /// assert_eq!(exact_prefix(b"127",   hex, 2), Some(18));
    /// assert_eq!(exact_prefix(b"254",   dec, 2), Some(25));
    /// assert_eq!(exact_prefix(b"255",   dec, 2), Some(25));
    /// assert_eq!(exact_prefix(b"256",   dec, 2), Some(25));
    /// assert_eq!(exact_prefix(b"1000",  dec, 2), Some(10));
    /// assert_eq!(exact_prefix(b"01000", dec, 2), Some(01));
    /// assert_eq!(exact_prefix(b"\0",    dec, 2), None); // NUL
    /// assert_eq!(exact_prefix(b"0x0A",  dec, 2), None);
    /// assert_eq!(exact_prefix(b"0x0A",  dec, 2), None);
    /// assert_eq!(exact_prefix(b"%0A",   dec, 2), None);
    /// ```
    pub const fn exact_prefix(s: &[u8], radix: DecodeRadix, len: usize) -> Option<u8> {
        exact_prefix!(u8, s, radix, len)
    }

    /// Decode the value if valid and smaller than the maximum of the type.
    ///
    /// This includes leading zeros.
    ///
    /// # Example
    ///
    /// ```rust
    /// # use constrs::num::{DecodeRadix, u8::decode};
    /// let dec = DecodeRadix::P10;
    /// let hex = DecodeRadix::P16;
    /// assert_eq!(decode(b"0",     dec), Some(000));
    /// assert_eq!(decode(b"1",     dec), Some(001));
    /// assert_eq!(decode(b"10",    dec), Some(010));
    /// assert_eq!(decode(b"000",   dec), Some(000));
    /// assert_eq!(decode(b"001",   dec), Some(001));
    /// assert_eq!(decode(b"009",   dec), Some(009));
    /// assert_eq!(decode(b"010",   dec), Some(010));
    /// assert_eq!(decode(b"01F",   dec), None);
    /// assert_eq!(decode(b"01F",   hex), Some(031));
    /// assert_eq!(decode(b"127",   dec), Some(127));
    /// assert_eq!(decode(b"254",   dec), Some(254));
    /// assert_eq!(decode(b"255",   dec), Some(255));
    /// assert_eq!(decode(b"256",   dec), None);
    /// assert_eq!(decode(b"1000",  dec), None);
    /// assert_eq!(decode(b"01000", dec), None);
    /// assert_eq!(decode(b"\0",    dec), None); // NUL
    /// assert_eq!(decode(b"0x0A",  dec), None);
    /// assert_eq!(decode(b"0x0A",  dec), None);
    /// assert_eq!(decode(b"%0A",   dec), None);
    /// ```
    pub const fn decode(s: &[u8], radix: DecodeRadix) -> Option<u8> {
        decode!(s, radix)
    }

    /// Decode [`digit`]s only if the length of the string is exactly as given (see [`decode`]).
    ///
    /// # Examples
    ///
    /// ```rust
    /// # use constrs::num::{DecodeRadix, u8::exact};
    /// let dec = DecodeRadix::P10;
    /// let hex = DecodeRadix::P16;
    /// assert_eq!(exact(b"0",     dec, 2), None); // less than 2 digits
    /// assert_eq!(exact(b"1",     dec, 2), None); // less than 2 digits
    /// assert_eq!(exact(b"1a",    dec, 2), None); // less than 2 valid digits
    /// assert_eq!(exact(b"10",    dec, 2), Some(10));
    /// assert_eq!(exact(b"10",    hex, 2), Some(16));
    /// assert_eq!(exact(b"000",   dec, 2), None); // more than 2 digits
    /// assert_eq!(exact(b"001",   dec, 2), None);
    /// assert_eq!(exact(b"009",   dec, 2), None);
    /// assert_eq!(exact(b"010",   dec, 2), None);
    /// assert_eq!(exact(b"01F",   dec, 2), None);
    /// assert_eq!(exact(b"01F",   hex, 2), None);
    /// assert_eq!(exact(b"127",   dec, 2), None);
    /// assert_eq!(exact(b"254",   dec, 2), None);
    /// assert_eq!(exact(b"255",   dec, 2), None);
    /// assert_eq!(exact(b"256",   dec, 2), None);
    /// assert_eq!(exact(b"1000",  dec, 2), None);
    /// assert_eq!(exact(b"01000", dec, 2), None);
    /// assert_eq!(exact(b"\0",    dec, 2), None); // NUL
    /// assert_eq!(exact(b"0x0A",  dec, 2), None);
    /// assert_eq!(exact(b"0x0A",  dec, 2), None);
    /// assert_eq!(exact(b"%0A",   dec, 2), None);
    /// ```
    pub const fn exact(s: &[u8], radix: DecodeRadix, len: usize) -> Option<u8> {
        exact!(u8, s, radix, len)
    }

    define_valid_items_type! {
        #[repr(u8)]
        /// The digits for the each given radix if it formats [`u8::MAX`].
        pub enum RadixDigits {
            /// 8, the number of digits for radix of [2](DecodeRadix::P2) ([`u8::BITS`]).
            P8 = 8,
            /// 6, the number of digits for radix of [3](DecodeRadix::P3).
            P6 = 6,
            /// 4, the number of digits for radices [4](DecodeRadix::P4)..=[6](DecodeRadix::P6).
            P4 = 4,
            /// 3, the number of digits for radices [7](DecodeRadix::P7)..=[15](DecodeRadix::P15).
            P3 = 3,
            /// 2, the number of digits for radices [16](DecodeRadix::P16)..=[36](DecodeRadix::P36).
            P2 = 2,
        }
    }

    fn_digits!(u8);

    /// Decode [`u8`] but only when exactly `n` number of digits that make a [`u8::MAX`] prefix.
    ///
    /// This includes leading zeros.
    ///
    /// # Example
    ///
    /// ```rust
    /// # use constrs::num::{DecodeRadix, u8::strict_prefix};
    /// let r = DecodeRadix::P16;
    /// assert_eq!(strict_prefix(b"00",    r), Some(0x00));
    /// assert_eq!(strict_prefix(b"01",    r), Some(0x01));
    /// assert_eq!(strict_prefix(b"09",    r), Some(0x09));
    /// assert_eq!(strict_prefix(b"0F",    r), Some(0x0F));
    /// assert_eq!(strict_prefix(b"10",    r), Some(0x10));
    /// assert_eq!(strict_prefix(b"7F",    r), Some(0x7F));
    /// assert_eq!(strict_prefix(b"FE",    r), Some(0xFE));
    /// assert_eq!(strict_prefix(b"FF",    r), Some(0xFF));
    /// assert_eq!(strict_prefix(b"100",   r), Some(0x10));
    /// assert_eq!(strict_prefix(b"\0",    r), None); // NUL
    /// assert_eq!(strict_prefix(b"0",     r), None);
    /// assert_eq!(strict_prefix(b"010",   r), Some(0x01));
    /// assert_eq!(strict_prefix(b"",      r), None);
    /// assert_eq!(strict_prefix(b"0Aaaa", r), Some(0x0A));
    /// assert_eq!(strict_prefix(b"0Aaaa", r), Some(0x0A));
    /// assert_eq!(strict_prefix(b"0x0A",  r), None);
    /// assert_eq!(strict_prefix(b"0x0A",  r), None);
    /// assert_eq!(strict_prefix(b"%0A",   r), None);
    /// ```
    ///
    /// [`u8`]: prim@u8
    pub const fn strict_prefix(s: &[u8], radix: DecodeRadix) -> Option<u8> {
        exact_prefix(s, radix, digits(radix) as usize)
    }

    /// Decode [`u8`] but only when exactly `n` number of digits that make a [`u8::MAX`].
    ///
    /// This includes leading zeros.
    ///
    /// # Example
    ///
    /// ```rust
    /// # use constrs::num::{DecodeRadix, u8::strict};
    /// let r = DecodeRadix::P16;
    /// assert_eq!(strict(b"00",    r), Some(0x00));
    /// assert_eq!(strict(b"01",    r), Some(0x01));
    /// assert_eq!(strict(b"09",    r), Some(0x09));
    /// assert_eq!(strict(b"0F",    r), Some(0x0F));
    /// assert_eq!(strict(b"10",    r), Some(0x10));
    /// assert_eq!(strict(b"7F",    r), Some(0x7F));
    /// assert_eq!(strict(b"FE",    r), Some(0xFE));
    /// assert_eq!(strict(b"FF",    r), Some(0xFF));
    /// assert_eq!(strict(b"100",   r), None);
    /// assert_eq!(strict(b"\0",    r), None); // NUL
    /// assert_eq!(strict(b"0",     r), None);
    /// assert_eq!(strict(b"",      r), None);
    /// assert_eq!(strict(b"0Aaaa", r), None);
    /// assert_eq!(strict(b"0Aaaa", r), None);
    /// assert_eq!(strict(b"0x0A",  r), None);
    /// assert_eq!(strict(b"0x0A",  r), None);
    /// assert_eq!(strict(b"%0A",   r), None);
    /// ```
    ///
    /// [`u8`]: prim@u8
    pub const fn strict(s: &[u8], radix: DecodeRadix) -> Option<u8> {
        exact(s, radix, digits(radix) as usize)
    }

    // TODO add try_from_[every_num_type_here]

    endian_fns!(u8);

    cmp_fns!(u8);

    decode_at_fns!(u8);
}

/// Helpers for [`prim@i8`].
pub mod i8 {
    use super::*;

    signed_int_impls!(i8, u8);

    endian_fns!(i8);

    cmp_fns!(i8);
}

/// Helpers for [`prim@usize`].
pub mod usize {
    use super::*;

    #[cfg(target_pointer_width = "16")]
    pub use super::u16 as back;

    #[cfg(target_pointer_width = "32")]
    pub use super::u32 as back;

    #[cfg(target_pointer_width = "64")]
    pub use super::u64 as back;

    pub use back::RadixDigits;

    /// Return the number of [`digit`]s to decode for [`usize::MAX`] in a given radix.
    ///
    /// # Panics
    ///
    /// If the radix is smaller than 2 or larger than 36 as in [`digit`].
    pub const fn digits(radix: DecodeRadix) -> RadixDigits {
        back::digits(radix)
    }

    decode_fns!(usize);

    unsigned_int_impls!(usize, isize);

    endian_fns!(usize);

    cmp_fns!(usize);

    decode_at_fns!(usize);
}

/// Helpers for [`prim@isize`].
pub mod isize {
    use super::*;

    signed_int_impls!(isize, usize);

    endian_fns!(isize);

    cmp_fns!(isize);
}

/// Helpers for [`prim@u16`].
///
/// [`u16::prefix`] in this module is almost euqal to [port state] parser (knowing it accepts
/// leading zeros) without the default port preferences.
///
/// [port state]:
/// https://url.spec.whatwg.org/commit-snapshots/8e14777cfa145b08a9fb735fe580ec0c366564c3/#port-state
pub mod u16 {
    use super::*;

    unsigned_int_impls!(u16, i16);

    define_valid_items_type! {
        #[repr(u8)]
        /// The digits for the each given radix if it formats [`u16::MAX`].
        pub enum RadixDigits {
            /// The number of digits for radix of [2](DecodeRadix::P2) ([`u16::BITS`]).
            P16 = 16,
            /// The number of digits for radix of [3](DecodeRadix::P3).
            P11 = 11,
            /// The number of digits for radix of [4](DecodeRadix::P4).
            P8 = 8,
            /// The number of digits for radices of [5](DecodeRadix::P5) & [6](DecodeRadix::P6).
            P7 = 7,
            /// The number of digits for radices of [7](DecodeRadix::P7)..=[9](DecodeRadix::P9).
            P6 = 6,
            /// The number of digits for radices of [10](DecodeRadix::P10)..=[15](DecodeRadix::P15).
            P5 = 5,
            /// The number of digits for radices of [15](DecodeRadix::P15)..=[36](DecodeRadix::P36).
            P4 = 4,
        }
    }

    fn_digits!(u16);

    decode_fns!(u16);

    endian_fns!(u16);

    cmp_fns!(u16);

    decode_at_fns!(u16);
}

/// Helpers for [`prim@i16`].
pub mod i16 {
    use super::*;

    signed_int_impls!(i16, u16);

    endian_fns!(i16);

    cmp_fns!(i16);
}

/// Helpers for [`prim@u32`].
pub mod u32 {
    use super::*;

    unsigned_int_impls!(u32, i32);

    define_valid_items_type! {
        #[repr(u8)]
        /// The digits for the each given radix if it formats [`u32::MAX`].
        pub enum RadixDigits {
            /// The number of digits for radix of [2](DecodeRadix::P2) ([`u32::BITS`]).
            P32 = 32,
            /// The number of digits for radix of [3](DecodeRadix::P3).
            P21 = 21,
            /// The number of digits for radix of [4](DecodeRadix::P4).
            P16 = 16,
            /// The number of digits for radix of [5](DecodeRadix::P5).
            P14 = 14,
            /// The number of digits for radix of [6](DecodeRadix::P6).
            P13 = 13,
            /// The number of digits for radix of [7](DecodeRadix::P7).
            P12 = 12,
            /// The number of digits for radices of [8](DecodeRadix::P8) & [9](DecodeRadix::P9).
            P11 = 11,
            /// The number of digits for radices of [10](DecodeRadix::P10) & [11](DecodeRadix::P11).
            P10 = 10,
            /// The number of digits for radices of [12](DecodeRadix::P12)..=[15](DecodeRadix::P15).
            P9 = 9,
            /// The number of digits for radices of [16](DecodeRadix::P16)..=[23](DecodeRadix::P23).
            P8 = 8,
            /// The number of digits for radices of [24](DecodeRadix::P24)..=[36](DecodeRadix::P36).
            P7 = 7,
        }
    }

    fn_digits!(u32);

    decode_fns!(u32);

    endian_fns!(u32);

    cmp_fns!(u32);

    decode_at_fns!(u32);
}

/// Helpers for [`prim@i32`].
pub mod i32 {
    use super::*;

    signed_int_impls!(i32, u32);

    endian_fns!(i32);

    cmp_fns!(i32);
}

/// Helpers for [`prim@u64`].
pub mod u64 {
    use super::*;

    unsigned_int_impls!(u64, i64);

    define_valid_items_type! {
        #[repr(u8)]
        /// The digits for the each given radix if it formats [`u64::MAX`].
        pub enum RadixDigits {
            /// The number of digits for radix of [2](DecodeRadix::P2) ([`u64::BITS`]).
            P64 = 64,
            /// The number of digits for radix of [3](DecodeRadix::P3).
            P41 = 41,
            /// The number of digits for radix of [4](DecodeRadix::P4).
            P32 = 32,
            /// The number of digits for radix of [5](DecodeRadix::P5).
            P28 = 28,
            /// The number of digits for radix of [6](DecodeRadix::P6).
            P25 = 25,
            /// The number of digits for radix of [7](DecodeRadix::P7).
            P23 = 23,
            /// The number of digits for radix of [8](DecodeRadix::P8).
            P22 = 22,
            /// The number of digits for radix of [9](DecodeRadix::P9).
            P21 = 21,
            /// The number of digits for radix of [10](DecodeRadix::P10).
            P20 = 20,
            /// The number of digits for radix of [11](DecodeRadix::P11).
            P19 = 19,
            /// The number of digits for radices of [12](DecodeRadix::P12) & [13](DecodeRadix::P13).
            P18 = 18,
            /// The number of digits for radices of [14](DecodeRadix::P14) & [15](DecodeRadix::P15).
            P17 = 17,
            /// The number of digits for radices of [16](DecodeRadix::P16)..=[19](DecodeRadix::P19).
            P16 = 16,
            /// The number of digits for radices of [20](DecodeRadix::P20)..=[23](DecodeRadix::P23).
            P15 = 15,
            /// The number of digits for radices of [24](DecodeRadix::P24)..=[30](DecodeRadix::P30).
            P14 = 14,
            /// The number of digits for radices of [30](DecodeRadix::P30)..=[36](DecodeRadix::P36).
            P13 = 13,
        }
    }

    fn_digits!(u64);

    decode_fns!(u64);

    endian_fns!(u64);

    cmp_fns!(u64);

    decode_at_fns!(u64);
}

/// Helpers for [`prim@i64`].
pub mod i64 {
    use super::*;

    signed_int_impls!(i64, u64);

    endian_fns!(i64);

    cmp_fns!(i64);
}

/// Helpers for [`prim@u128`].
pub mod u128 {
    use super::*;

    unsigned_int_impls!(u128, i128);

    define_valid_items_type! {
        #[repr(u8)]
        /// The digits for the each given radix if it formats [`u128::MAX`].
        pub enum RadixDigits {
            /// The number of digits for radix of [2](DecodeRadix::P2) ([`u128::BITS`]).
            P128 = 128,
            /// The number of digits for radix of [3](DecodeRadix::P3).
            P81 = 81,
            /// The number of digits for radix of [4](DecodeRadix::P4).
            P64 = 64,
            /// The number of digits for radix of [5](DecodeRadix::P5).
            P56 = 56,
            /// The number of digits for radix of [6](DecodeRadix::P6).
            P50 = 50,
            /// The number of digits for radix of [7](DecodeRadix::P7).
            P46 = 46,
            /// The number of digits for radix of [8](DecodeRadix::P8).
            P43 = 43,
            /// The number of digits for radix of [9](DecodeRadix::P9).
            P41 = 41,
            /// The number of digits for radix of [10](DecodeRadix::P10).
            P39 = 39,
            /// The number of digits for radix of [11](DecodeRadix::P11).
            P38 = 38,
            /// The number of digits for radix of [12](DecodeRadix::P12).
            P36 = 36,
            /// The number of digits for radix of [13](DecodeRadix::P13).
            P35 = 35,
            /// The number of digits for radix of [14](DecodeRadix::P14).
            P34 = 34,
            /// The number of digits for radix of [15](DecodeRadix::P15).
            P33 = 33,
            /// The number of digits for radices of [16](DecodeRadix::P16) & [17](DecodeRadix::P17).
            P32 = 32,
            /// The number of digits for radices of [18](DecodeRadix::P18) & [19](DecodeRadix::P19).
            P31 = 31,
            /// The number of digits for radices of [20](DecodeRadix::P20) & [21](DecodeRadix::P21).
            P30 = 30,
            /// The number of digits for radices of [22](DecodeRadix::P22) & [23](DecodeRadix::P23).
            P29 = 29,
            /// The number of digits for radices of [24](DecodeRadix::P24)..=[26](DecodeRadix::P26).
            P28 = 28,
            /// The number of digits for radices of [27](DecodeRadix::P27)..=[30](DecodeRadix::P30).
            P27 = 27,
            /// The number of digits for radices of [31](DecodeRadix::P31)..=[34](DecodeRadix::P34).
            P26 = 26,
            /// The number of digits for radices of [35](DecodeRadix::P35) & [36](DecodeRadix::P36).
            P25 = 25,
        }
    }

    fn_digits!(u128);

    decode_fns!(u128);

    endian_fns!(u128);

    cmp_fns!(u128);

    decode_at_fns!(u128);
}

/// Helpers for [`prim@i128`].
pub mod i128 {
    use super::*;

    signed_int_impls!(i128, u128);

    endian_fns!(i128);

    cmp_fns!(i128);
}

macro_rules! float_to_int {
    (
        $unsaturating:ident,
        $saturating:ident,
        $no_fract_unsaturating: ident,
        $no_fract_saturating: ident:
        ($Float:ty) -> $low:ident < $Int:ident < $high:ident
    ) => {
        #[doc = concat!(
            "The previous lower value before [`", stringify!($Int), "::MIN`] representable ",
            "by a [`prim@", stringify!($Float), "`].",
        )]
        ///
        #[doc = concat!("See also [`", stringify!($low), "`] for the upper bound.")]
        ///
        /// This is copied from a private section of "convert_float_to_int" feature flag (#67057)
        /// (see <https://doc.rust-lang.org/src/core/convert/num.rs.html#20>).
        pub const $low: $Float = {
            let int_min = <$Int>::MIN as $Float;
            let one_below_if_representable = int_min - 1.0;
            if one_below_if_representable == int_min {
                next_down(int_min)
            } else {
                one_below_if_representable
            }
        };

        #[doc = concat!(
            "The next higher value after [`", stringify!($Int), "::MAX`] representable ",
            "by a [`prim@", stringify!($Float), "`].",
        )]
        ///
        #[doc = concat!("See also [`", stringify!($low), "`] for the lower bound.")]
        ///
        /// This is copied from a private section of "convert_float_to_int" feature flag (#67057)
        /// (see <https://doc.rust-lang.org/src/core/convert/num.rs.html#20>).
        pub const $high: $Float = {
            let half = (<$Int>::MAX / 2) + 1;
            half as $Float + half as $Float
        };

        #[doc = concat!(
            "Run <code>value as [`prim@", stringify!($Int), "`]</code> (rounding) if fits in ",
            "the range.",
        )]
        ///
        #[doc = concat!(
            "Rounds toward zero and the [`prim@", stringify!($Int), "`] range must be strinctly ",
            "larger than [`", stringify!($low), "`] and ",
            "strictly smaller than [`", stringify!($high), "`]. Also maps `NaN` to zero.",
        )]
        ///
        /// If no [`Option`] is desired, simply use `value as _` directly.
        #[doc = concat!(
            "Use [`", stringify!($unsaturating), "`] if `NaN` and infinity are unacceptable.",
        )]
        ///
        #[doc = concat!(
            "Mapping `NaN` and infinity to [`", stringify!($Int), "::MIN`] is the closest ",
            "behavior to <code>static_cast<[prim@", stringify!($Int) , "]>(value)</code> in C++. ",
            "See [`", stringify!($unsaturating), "`] for examples.",
            // TODO cite the C++ reference on the behavior of static_cast
        )]
        pub const fn $saturating(value: $Float) -> Option<$Int> {
            if $low < value && value < $high {
                Some(value as _)
            } else {
                None
            }
        }

        #[doc = concat!("[`", stringify!($saturating), "`] but not accepting `NaN` or infinite.")]
        ///
        #[doc = concat!(
            "Mapping `NaN` and infinity to [`", stringify!($Int), "::MIN`] is the closest ",
            "behavior to `static_cast<{integer}>()` in C++. This behavior is not function here. ",
            "See the examples for an equivalent.",
        )]
        ///
        /// # Examples
        ///
        #[doc = concat!(
            "The following is a good enough equal to ",
            "<code>static_cast<[prim@", stringify!($Int) , "]>(value)</code> in C++:",
        )]
        ///
        /// ```rust
        #[doc = concat!(
            "# use constrs::num::", stringify!($Float), "::", stringify!($unsaturating), ";",
        )]
        #[doc = concat!(
            "const fn cpp_static_cast (value: ", stringify!($Float), ") -> ", stringify!($Int), " {"
        )]
        #[doc = concat!("    match ", stringify!($unsaturating), "(value) {")]
        ///         Some(v) => v,
        #[doc = concat!("        None => ", stringify!($Int), "::MIN,")]
        ///     }
        /// }
        /// ```
        pub const fn $unsaturating(value: $Float) -> Option<$Int> {
            if value.is_finite() {
                return $saturating(value);
            }
            None
        }

        #[doc = concat!(
            "[`", stringify!($saturating), "`] but not accepting ",
            "non-integer [`prim@", stringify!($Int), "`]."
        )]
        ///
        #[doc = concat!(
            "Use [`", stringify!($no_fract_unsaturating), "`] if `NaN` and infinite are ",
            "unacceptable. Use [`", stringify!($saturating), "`] if the value is to be rounded ",
            "towards 0.",
        )]
        pub const fn $no_fract_saturating(value: $Float) -> Option<$Int> {
            // `fract` and `trunc` are not available in 1.85 so a rounding (`as`) is used instead.
            let Some(int) = $saturating(value) else {
                return None;
            };
            if int != value as $Int {
                return None;
            }
            Some(int)
        }

        #[doc = concat!(
            "[`", stringify!($unsaturating), "`] but not accepting ",
            "non-integer [`prim@", stringify!($Int), "`].\n",
            "\n",
            "Use [`", stringify!($no_fract_saturating), "`] if `NaN` and infinite are ",
            "acceptable.\n",
            "Use [`", stringify!($unsaturating), "`] if the value is to be rounded towards 0.\n",
        )]
        pub const fn $no_fract_unsaturating(value: $Float) -> Option<$Int> {
            // `fract` and `trunc` are not available in 1.85 so a rounding (`as`) is used instead.
            let Some(int) = $unsaturating(value) else {
                return None;
            };
            if int != value as $Int {
                return None;
            }
            Some(int)
        }
    };
}

macro_rules! float_fns {
    ($ty:ty) => {
        #[doc = concat!(
            "Copy of `", stringify!($ty), "::BITS` (currently `experimental`, #151073).\n",
        )]
        pub const BITS: u8 = UInt::BITS as u8;

        #[doc = concat!(
            "Copy of `", stringify!($ty), "::SIGN_MASK` (currently `experimental`, #154064).\n",
        )]
        pub const SIGN_MASK: UInt = 1 << (UInt::BITS - 1);

        #[doc = concat!("Copy of `", stringify!($ty), "::next_up` (available in 1.86.0).\n")]
        pub const fn next_up(value: $ty) -> $ty {
            let bits = value.to_bits();
            if value.is_nan() || bits == <$ty>::INFINITY.to_bits() {
                return value;
            }

            let abs = bits & !SIGN_MASK;
            let next_bits = if abs == 0 {
                1 // TINY_BITS = minimum representable positive value (min subnorm)
            } else if bits == abs {
                bits + 1
            } else {
                bits - 1
            };
            <$ty>::from_bits(next_bits)
        }

        #[doc = concat!("Copy of `", stringify!($ty), "::next_down` (available in 1.86.0).\n")]
        pub const fn next_down(value: $ty) -> $ty {
            let bits = value.to_bits();
            if value.is_nan() || bits == <$ty>::NEG_INFINITY.to_bits() {
                return value;
            }

            let abs = bits & !SIGN_MASK;
            let next_bits = if abs == 0 {
                1 | SIGN_MASK // NEG_TINY_BITS
            } else if bits == abs {
                bits - 1
            } else {
                bits + 1
            };
            <$ty>::from_bits(next_bits)
        }

        /// Return true only for `-0.0`.
        pub const fn is_negative_zero(value: $ty) -> bool {
            value.to_bits() == SIGN_MASK
        }

        float_to_int! {
            to_u8_checked,
            to_u8_saturating_checked,
            to_u8_no_fract_checked,
            to_u8_no_fract_saturating_checked:
                ($ty) -> U8_LOW_THRESHOLD < u8 < U8_HIGH_THRESHOLD
        }
        float_to_int! {
            to_i8_checked,
            to_i8_saturating_checked,
            to_i8_no_fract_checked,
            to_i8_no_fract_saturating_checked:
                ($ty) -> I8_LOW_THRESHOLD < i8 < I8_HIGH_THRESHOLD
        }
        float_to_int! {
            to_u16_checked,
            to_u16_saturating_checked,
            to_u16_no_fract_checked,
            to_u16_no_fract_saturating_checked:
                ($ty) -> U16_LOW_THRESHOLD < u16 < U16_HIGH_THRESHOLD
        }
        float_to_int! {
            to_i16_checked,
            to_i16_saturating_checked,
            to_i16_no_fract_checked,
            to_i16_no_fract_saturating_checked:
                ($ty) -> I16_LOW_THRESHOLD < i16 < I16_HIGH_THRESHOLD
        }
        float_to_int! {
            to_u32_checked,
            to_u32_saturating_checked,
            to_u32_no_fract_checked,
            to_u32_no_fract_saturating_checked:
                ($ty) -> U32_LOW_THRESHOLD < u32 < U32_HIGH_THRESHOLD
        }
        float_to_int! {
            to_i32_checked,
            to_i32_saturating_checked,
            to_i32_no_fract_checked,
            to_i32_no_fract_saturating_checked:
                ($ty) -> I32_LOW_THRESHOLD < i32 < I32_HIGH_THRESHOLD
        }
        float_to_int! {
            to_u64_checked,
            to_u64_saturating_checked,
            to_u64_no_fract_checked,
            to_u64_no_fract_saturating_checked:
                ($ty) -> U64_LOW_THRESHOLD < u64 < U64_HIGH_THRESHOLD
        }
        float_to_int! {
            to_i64_checked,
            to_i64_saturating_checked,
            to_i64_no_fract_checked,
            to_i64_no_fract_saturating_checked:
                ($ty) -> I64_LOW_THRESHOLD < i64 < I64_HIGH_THRESHOLD
        }
        float_to_int! {
            to_u128_checked,
            to_u128_saturating_checked,
            to_u128_no_fract_checked,
            to_u128_no_fract_saturating_checked:
                ($ty) -> U128_LOW_THRESHOLD < u128 < U128_HIGH_THRESHOLD
        }
        float_to_int! {
            to_i128_checked,
            to_i128_saturating_checked,
            to_i128_no_fract_checked,
            to_i128_no_fract_saturating_checked:
                ($ty) -> I128_LOW_THRESHOLD < i128 < I128_HIGH_THRESHOLD
        }
    };
}

/// Helpers for [`prim@f32`].
///
/// Float do not implement [`core::cmp::Ord`] as others, hence there are not `min` or `max`
/// functions here. Use the built-in functions of the primitive (e.g. [`f32::max`] and [`f32::min`])
/// which are
/// const.
pub mod f32 {
    use super::*;

    /// The integer with the same number of bits.
    pub type Int = i32;

    /// The unsigned integer with the same number of bits.
    pub type UInt = u32;

    endian_fns!(f32);

    float_fns!(f32);
}

/// Helpers for [`prim@f64`] (similar to [`mod@f32`], see that for more details).
pub mod f64 {
    use super::*;

    /// The integer with the same number of bits.
    pub type Int = i64;

    /// The unsigned integer with the same number of bits.
    pub type UInt = u64;

    endian_fns!(f64);

    float_fns!(f64);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_prefix() {
        assert_eq!(
            u32::le_prefix(&[0xDE, 0xAD, 0xBE, 0xEF, 0x01, 0xFE]),
            Some(0xEFBE_ADDE),
        );
    }

    #[test]
    fn be_prefix() {
        assert_eq!(
            u32::be_prefix(&[0xEF, 0xBE, 0xAD, 0xDE, 0x01, 0xFE]),
            Some(0xEFBE_ADDE),
        );
    }

    mod encode_u8 {
        use super::*;

        /// Encode and check a radix.
        ///
        /// If given inputs like `b!(R=radix, number => "string", number2 => "string2")`
        /// selective checks can happen, if given an list like `b!(radix, "string",
        /// "string2", ...)` numbers are checked in the given order (provide a exactly 256
        /// elements for 0 to 255).
        macro_rules! b {
            ($r:literal, $v:expr => $s:expr $(, $vs:expr => $ss:expr)+$(,)?) => {
                b!($r, $v => $s);
                $(b!($r, $vs => $ss);)+
            };

            ($r:literal, $v:expr => $s:expr$(,)?) => {
                {
                    let mut buf = [0u8; 255];
                    let result = u8::encode($v, const { EncodeRadix::try_from_inner($r).unwrap() }, &mut buf);
                    assert_eq!(result, $s, concat!(
                        stringify!($v),
                        " expected to return ",
                        stringify!($s),
                        " in radix ",
                        stringify!($r),
                    ));
                }
            };

            ($r:literal, $s:literal $(, $ss:literal)* $(,)?) => {
                {
                    let arr = [$s $(, $ss)*];
                    if arr.len() != 256 {
                        panic!("expected exactly 256 ordered strings for each of u8 variants")
                    }
                    for (i, s) in arr.into_iter().enumerate() {
                        b!($r, i as u8 => s);
                    }
                }
            };
        }

        #[test]
        fn test_r0() {
            b!(
                0, "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "",
                "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "",
                "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "",
                "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "",
                "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "",
                "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "",
                "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "",
                "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "",
                "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "",
                "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "",
                "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "",
                "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "",
                "", "", "", "", ""
            );
        }

        #[test]
        fn test_r1() {
            // radix 1 is the number of zeros - 1.
            b!(1, 0 => "0", 1 => "00", 2 => "000");
        }

        #[test]
        fn test_r2() {
            for i in 0..=255 {
                let mut buf = [0u8; 8];
                let result = u8::encode(i, EncodeRadix::P2, &mut buf);
                assert_eq!(result, format!("{i:b}"));
            }
        }

        #[test]
        fn test_r3() {
            b!(
                3, "0", "1", "2", "10", "11", "12", "20", "21", "22", "100", "101", "102", "110",
                "111", "112", "120", "121", "122", "200", "201", "202", "210", "211", "212", "220",
                "221", "222", "1000", "1001", "1002", "1010", "1011", "1012", "1020", "1021",
                "1022", "1100", "1101", "1102", "1110", "1111", "1112", "1120", "1121", "1122",
                "1200", "1201", "1202", "1210", "1211", "1212", "1220", "1221", "1222", "2000",
                "2001", "2002", "2010", "2011", "2012", "2020", "2021", "2022", "2100", "2101",
                "2102", "2110", "2111", "2112", "2120", "2121", "2122", "2200", "2201", "2202",
                "2210", "2211", "2212", "2220", "2221", "2222", "10000", "10001", "10002", "10010",
                "10011", "10012", "10020", "10021", "10022", "10100", "10101", "10102", "10110",
                "10111", "10112", "10120", "10121", "10122", "10200", "10201", "10202", "10210",
                "10211", "10212", "10220", "10221", "10222", "11000", "11001", "11002", "11010",
                "11011", "11012", "11020", "11021", "11022", "11100", "11101", "11102", "11110",
                "11111", "11112", "11120", "11121", "11122", "11200", "11201", "11202", "11210",
                "11211", "11212", "11220", "11221", "11222", "12000", "12001", "12002", "12010",
                "12011", "12012", "12020", "12021", "12022", "12100", "12101", "12102", "12110",
                "12111", "12112", "12120", "12121", "12122", "12200", "12201", "12202", "12210",
                "12211", "12212", "12220", "12221", "12222", "20000", "20001", "20002", "20010",
                "20011", "20012", "20020", "20021", "20022", "20100", "20101", "20102", "20110",
                "20111", "20112", "20120", "20121", "20122", "20200", "20201", "20202", "20210",
                "20211", "20212", "20220", "20221", "20222", "21000", "21001", "21002", "21010",
                "21011", "21012", "21020", "21021", "21022", "21100", "21101", "21102", "21110",
                "21111", "21112", "21120", "21121", "21122", "21200", "21201", "21202", "21210",
                "21211", "21212", "21220", "21221", "21222", "22000", "22001", "22002", "22010",
                "22011", "22012", "22020", "22021", "22022", "22100", "22101", "22102", "22110",
                "22111", "22112", "22120", "22121", "22122", "22200", "22201", "22202", "22210",
                "22211", "22212", "22220", "22221", "22222", "100000", "100001", "100002",
                "100010", "100011", "100012", "100020", "100021", "100022", "100100", "100101",
                "100102", "100110"
            );
        }

        #[test]
        fn test_r4() {
            b!(
                4, "0", "1", "2", "3", "10", "11", "12", "13", "20", "21", "22", "23", "30", "31",
                "32", "33", "100", "101", "102", "103", "110", "111", "112", "113", "120", "121",
                "122", "123", "130", "131", "132", "133", "200", "201", "202", "203", "210", "211",
                "212", "213", "220", "221", "222", "223", "230", "231", "232", "233", "300", "301",
                "302", "303", "310", "311", "312", "313", "320", "321", "322", "323", "330", "331",
                "332", "333", "1000", "1001", "1002", "1003", "1010", "1011", "1012", "1013",
                "1020", "1021", "1022", "1023", "1030", "1031", "1032", "1033", "1100", "1101",
                "1102", "1103", "1110", "1111", "1112", "1113", "1120", "1121", "1122", "1123",
                "1130", "1131", "1132", "1133", "1200", "1201", "1202", "1203", "1210", "1211",
                "1212", "1213", "1220", "1221", "1222", "1223", "1230", "1231", "1232", "1233",
                "1300", "1301", "1302", "1303", "1310", "1311", "1312", "1313", "1320", "1321",
                "1322", "1323", "1330", "1331", "1332", "1333", "2000", "2001", "2002", "2003",
                "2010", "2011", "2012", "2013", "2020", "2021", "2022", "2023", "2030", "2031",
                "2032", "2033", "2100", "2101", "2102", "2103", "2110", "2111", "2112", "2113",
                "2120", "2121", "2122", "2123", "2130", "2131", "2132", "2133", "2200", "2201",
                "2202", "2203", "2210", "2211", "2212", "2213", "2220", "2221", "2222", "2223",
                "2230", "2231", "2232", "2233", "2300", "2301", "2302", "2303", "2310", "2311",
                "2312", "2313", "2320", "2321", "2322", "2323", "2330", "2331", "2332", "2333",
                "3000", "3001", "3002", "3003", "3010", "3011", "3012", "3013", "3020", "3021",
                "3022", "3023", "3030", "3031", "3032", "3033", "3100", "3101", "3102", "3103",
                "3110", "3111", "3112", "3113", "3120", "3121", "3122", "3123", "3130", "3131",
                "3132", "3133", "3200", "3201", "3202", "3203", "3210", "3211", "3212", "3213",
                "3220", "3221", "3222", "3223", "3230", "3231", "3232", "3233", "3300", "3301",
                "3302", "3303", "3310", "3311", "3312", "3313", "3320", "3321", "3322", "3323",
                "3330", "3331", "3332", "3333",
            );
        }

        #[test]
        fn test_r5() {
            b!(
                5, "0", "1", "2", "3", "4", "10", "11", "12", "13", "14", "20", "21", "22", "23",
                "24", "30", "31", "32", "33", "34", "40", "41", "42", "43", "44", "100", "101",
                "102", "103", "104", "110", "111", "112", "113", "114", "120", "121", "122", "123",
                "124", "130", "131", "132", "133", "134", "140", "141", "142", "143", "144", "200",
                "201", "202", "203", "204", "210", "211", "212", "213", "214", "220", "221", "222",
                "223", "224", "230", "231", "232", "233", "234", "240", "241", "242", "243", "244",
                "300", "301", "302", "303", "304", "310", "311", "312", "313", "314", "320", "321",
                "322", "323", "324", "330", "331", "332", "333", "334", "340", "341", "342", "343",
                "344", "400", "401", "402", "403", "404", "410", "411", "412", "413", "414", "420",
                "421", "422", "423", "424", "430", "431", "432", "433", "434", "440", "441", "442",
                "443", "444", "1000", "1001", "1002", "1003", "1004", "1010", "1011", "1012",
                "1013", "1014", "1020", "1021", "1022", "1023", "1024", "1030", "1031", "1032",
                "1033", "1034", "1040", "1041", "1042", "1043", "1044", "1100", "1101", "1102",
                "1103", "1104", "1110", "1111", "1112", "1113", "1114", "1120", "1121", "1122",
                "1123", "1124", "1130", "1131", "1132", "1133", "1134", "1140", "1141", "1142",
                "1143", "1144", "1200", "1201", "1202", "1203", "1204", "1210", "1211", "1212",
                "1213", "1214", "1220", "1221", "1222", "1223", "1224", "1230", "1231", "1232",
                "1233", "1234", "1240", "1241", "1242", "1243", "1244", "1300", "1301", "1302",
                "1303", "1304", "1310", "1311", "1312", "1313", "1314", "1320", "1321", "1322",
                "1323", "1324", "1330", "1331", "1332", "1333", "1334", "1340", "1341", "1342",
                "1343", "1344", "1400", "1401", "1402", "1403", "1404", "1410", "1411", "1412",
                "1413", "1414", "1420", "1421", "1422", "1423", "1424", "1430", "1431", "1432",
                "1433", "1434", "1440", "1441", "1442", "1443", "1444", "2000", "2001", "2002",
                "2003", "2004", "2010",
            );
        }

        #[test]
        fn test_r6() {
            b!(
                6, "0", "1", "2", "3", "4", "5", "10", "11", "12", "13", "14", "15", "20", "21",
                "22", "23", "24", "25", "30", "31", "32", "33", "34", "35", "40", "41", "42", "43",
                "44", "45", "50", "51", "52", "53", "54", "55", "100", "101", "102", "103", "104",
                "105", "110", "111", "112", "113", "114", "115", "120", "121", "122", "123", "124",
                "125", "130", "131", "132", "133", "134", "135", "140", "141", "142", "143", "144",
                "145", "150", "151", "152", "153", "154", "155", "200", "201", "202", "203", "204",
                "205", "210", "211", "212", "213", "214", "215", "220", "221", "222", "223", "224",
                "225", "230", "231", "232", "233", "234", "235", "240", "241", "242", "243", "244",
                "245", "250", "251", "252", "253", "254", "255", "300", "301", "302", "303", "304",
                "305", "310", "311", "312", "313", "314", "315", "320", "321", "322", "323", "324",
                "325", "330", "331", "332", "333", "334", "335", "340", "341", "342", "343", "344",
                "345", "350", "351", "352", "353", "354", "355", "400", "401", "402", "403", "404",
                "405", "410", "411", "412", "413", "414", "415", "420", "421", "422", "423", "424",
                "425", "430", "431", "432", "433", "434", "435", "440", "441", "442", "443", "444",
                "445", "450", "451", "452", "453", "454", "455", "500", "501", "502", "503", "504",
                "505", "510", "511", "512", "513", "514", "515", "520", "521", "522", "523", "524",
                "525", "530", "531", "532", "533", "534", "535", "540", "541", "542", "543", "544",
                "545", "550", "551", "552", "553", "554", "555", "1000", "1001", "1002", "1003",
                "1004", "1005", "1010", "1011", "1012", "1013", "1014", "1015", "1020", "1021",
                "1022", "1023", "1024", "1025", "1030", "1031", "1032", "1033", "1034", "1035",
                "1040", "1041", "1042", "1043", "1044", "1045", "1050", "1051", "1052", "1053",
                "1054", "1055", "1100", "1101", "1102", "1103",
            );
        }

        #[test]
        fn test_r7() {
            b!(
                7, "0", "1", "2", "3", "4", "5", "6", "10", "11", "12", "13", "14", "15", "16",
                "20", "21", "22", "23", "24", "25", "26", "30", "31", "32", "33", "34", "35", "36",
                "40", "41", "42", "43", "44", "45", "46", "50", "51", "52", "53", "54", "55", "56",
                "60", "61", "62", "63", "64", "65", "66", "100", "101", "102", "103", "104", "105",
                "106", "110", "111", "112", "113", "114", "115", "116", "120", "121", "122", "123",
                "124", "125", "126", "130", "131", "132", "133", "134", "135", "136", "140", "141",
                "142", "143", "144", "145", "146", "150", "151", "152", "153", "154", "155", "156",
                "160", "161", "162", "163", "164", "165", "166", "200", "201", "202", "203", "204",
                "205", "206", "210", "211", "212", "213", "214", "215", "216", "220", "221", "222",
                "223", "224", "225", "226", "230", "231", "232", "233", "234", "235", "236", "240",
                "241", "242", "243", "244", "245", "246", "250", "251", "252", "253", "254", "255",
                "256", "260", "261", "262", "263", "264", "265", "266", "300", "301", "302", "303",
                "304", "305", "306", "310", "311", "312", "313", "314", "315", "316", "320", "321",
                "322", "323", "324", "325", "326", "330", "331", "332", "333", "334", "335", "336",
                "340", "341", "342", "343", "344", "345", "346", "350", "351", "352", "353", "354",
                "355", "356", "360", "361", "362", "363", "364", "365", "366", "400", "401", "402",
                "403", "404", "405", "406", "410", "411", "412", "413", "414", "415", "416", "420",
                "421", "422", "423", "424", "425", "426", "430", "431", "432", "433", "434", "435",
                "436", "440", "441", "442", "443", "444", "445", "446", "450", "451", "452", "453",
                "454", "455", "456", "460", "461", "462", "463", "464", "465", "466", "500", "501",
                "502", "503", "504", "505", "506", "510", "511", "512", "513",
            );
        }

        #[test]
        fn test_r8() {
            for i in 0..=255 {
                let mut buf = [0u8; 3];
                let result = u8::encode(i, EncodeRadix::P8, &mut buf);
                assert_eq!(result, format!("{i:o}"));
            }
        }

        #[test]
        fn test_r9() {
            b!(
                9, "0", "1", "2", "3", "4", "5", "6", "7", "8", "10", "11", "12", "13", "14", "15",
                "16", "17", "18", "20", "21", "22", "23", "24", "25", "26", "27", "28", "30", "31",
                "32", "33", "34", "35", "36", "37", "38", "40", "41", "42", "43", "44", "45", "46",
                "47", "48", "50", "51", "52", "53", "54", "55", "56", "57", "58", "60", "61", "62",
                "63", "64", "65", "66", "67", "68", "70", "71", "72", "73", "74", "75", "76", "77",
                "78", "80", "81", "82", "83", "84", "85", "86", "87", "88", "100", "101", "102",
                "103", "104", "105", "106", "107", "108", "110", "111", "112", "113", "114", "115",
                "116", "117", "118", "120", "121", "122", "123", "124", "125", "126", "127", "128",
                "130", "131", "132", "133", "134", "135", "136", "137", "138", "140", "141", "142",
                "143", "144", "145", "146", "147", "148", "150", "151", "152", "153", "154", "155",
                "156", "157", "158", "160", "161", "162", "163", "164", "165", "166", "167", "168",
                "170", "171", "172", "173", "174", "175", "176", "177", "178", "180", "181", "182",
                "183", "184", "185", "186", "187", "188", "200", "201", "202", "203", "204", "205",
                "206", "207", "208", "210", "211", "212", "213", "214", "215", "216", "217", "218",
                "220", "221", "222", "223", "224", "225", "226", "227", "228", "230", "231", "232",
                "233", "234", "235", "236", "237", "238", "240", "241", "242", "243", "244", "245",
                "246", "247", "248", "250", "251", "252", "253", "254", "255", "256", "257", "258",
                "260", "261", "262", "263", "264", "265", "266", "267", "268", "270", "271", "272",
                "273", "274", "275", "276", "277", "278", "280", "281", "282", "283", "284", "285",
                "286", "287", "288", "300", "301", "302", "303", "304", "305", "306", "307", "308",
                "310", "311", "312", "313",
            );
        }

        #[test]
        fn test_r10() {
            for i in 0..=255 {
                let mut buf = [0u8; 3];
                let result = u8::encode(i, EncodeRadix::P10, &mut buf);
                assert_eq!(result, format!("{i}"));
            }
        }

        #[test]
        fn test_r11() {
            b!(
                11, "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "a", "10", "11", "12", "13",
                "14", "15", "16", "17", "18", "19", "1a", "20", "21", "22", "23", "24", "25", "26",
                "27", "28", "29", "2a", "30", "31", "32", "33", "34", "35", "36", "37", "38", "39",
                "3a", "40", "41", "42", "43", "44", "45", "46", "47", "48", "49", "4a", "50", "51",
                "52", "53", "54", "55", "56", "57", "58", "59", "5a", "60", "61", "62", "63", "64",
                "65", "66", "67", "68", "69", "6a", "70", "71", "72", "73", "74", "75", "76", "77",
                "78", "79", "7a", "80", "81", "82", "83", "84", "85", "86", "87", "88", "89", "8a",
                "90", "91", "92", "93", "94", "95", "96", "97", "98", "99", "9a", "a0", "a1", "a2",
                "a3", "a4", "a5", "a6", "a7", "a8", "a9", "aa", "100", "101", "102", "103", "104",
                "105", "106", "107", "108", "109", "10a", "110", "111", "112", "113", "114", "115",
                "116", "117", "118", "119", "11a", "120", "121", "122", "123", "124", "125", "126",
                "127", "128", "129", "12a", "130", "131", "132", "133", "134", "135", "136", "137",
                "138", "139", "13a", "140", "141", "142", "143", "144", "145", "146", "147", "148",
                "149", "14a", "150", "151", "152", "153", "154", "155", "156", "157", "158", "159",
                "15a", "160", "161", "162", "163", "164", "165", "166", "167", "168", "169", "16a",
                "170", "171", "172", "173", "174", "175", "176", "177", "178", "179", "17a", "180",
                "181", "182", "183", "184", "185", "186", "187", "188", "189", "18a", "190", "191",
                "192", "193", "194", "195", "196", "197", "198", "199", "19a", "1a0", "1a1", "1a2",
                "1a3", "1a4", "1a5", "1a6", "1a7", "1a8", "1a9", "1aa", "200", "201", "202", "203",
                "204", "205", "206", "207", "208", "209", "20a", "210", "211", "212",
            );
        }

        #[test]
        fn test_r12() {
            b!(
                12, "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "a", "b", "10", "11", "12",
                "13", "14", "15", "16", "17", "18", "19", "1a", "1b", "20", "21", "22", "23", "24",
                "25", "26", "27", "28", "29", "2a", "2b", "30", "31", "32", "33", "34", "35", "36",
                "37", "38", "39", "3a", "3b", "40", "41", "42", "43", "44", "45", "46", "47", "48",
                "49", "4a", "4b", "50", "51", "52", "53", "54", "55", "56", "57", "58", "59", "5a",
                "5b", "60", "61", "62", "63", "64", "65", "66", "67", "68", "69", "6a", "6b", "70",
                "71", "72", "73", "74", "75", "76", "77", "78", "79", "7a", "7b", "80", "81", "82",
                "83", "84", "85", "86", "87", "88", "89", "8a", "8b", "90", "91", "92", "93", "94",
                "95", "96", "97", "98", "99", "9a", "9b", "a0", "a1", "a2", "a3", "a4", "a5", "a6",
                "a7", "a8", "a9", "aa", "ab", "b0", "b1", "b2", "b3", "b4", "b5", "b6", "b7", "b8",
                "b9", "ba", "bb", "100", "101", "102", "103", "104", "105", "106", "107", "108",
                "109", "10a", "10b", "110", "111", "112", "113", "114", "115", "116", "117", "118",
                "119", "11a", "11b", "120", "121", "122", "123", "124", "125", "126", "127", "128",
                "129", "12a", "12b", "130", "131", "132", "133", "134", "135", "136", "137", "138",
                "139", "13a", "13b", "140", "141", "142", "143", "144", "145", "146", "147", "148",
                "149", "14a", "14b", "150", "151", "152", "153", "154", "155", "156", "157", "158",
                "159", "15a", "15b", "160", "161", "162", "163", "164", "165", "166", "167", "168",
                "169", "16a", "16b", "170", "171", "172", "173", "174", "175", "176", "177", "178",
                "179", "17a", "17b", "180", "181", "182", "183", "184", "185", "186", "187", "188",
                "189", "18a", "18b", "190", "191", "192", "193",
            );
        }

        #[test]
        fn test_r13() {
            b!(
                13, "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "a", "b", "c", "10", "11",
                "12", "13", "14", "15", "16", "17", "18", "19", "1a", "1b", "1c", "20", "21", "22",
                "23", "24", "25", "26", "27", "28", "29", "2a", "2b", "2c", "30", "31", "32", "33",
                "34", "35", "36", "37", "38", "39", "3a", "3b", "3c", "40", "41", "42", "43", "44",
                "45", "46", "47", "48", "49", "4a", "4b", "4c", "50", "51", "52", "53", "54", "55",
                "56", "57", "58", "59", "5a", "5b", "5c", "60", "61", "62", "63", "64", "65", "66",
                "67", "68", "69", "6a", "6b", "6c", "70", "71", "72", "73", "74", "75", "76", "77",
                "78", "79", "7a", "7b", "7c", "80", "81", "82", "83", "84", "85", "86", "87", "88",
                "89", "8a", "8b", "8c", "90", "91", "92", "93", "94", "95", "96", "97", "98", "99",
                "9a", "9b", "9c", "a0", "a1", "a2", "a3", "a4", "a5", "a6", "a7", "a8", "a9", "aa",
                "ab", "ac", "b0", "b1", "b2", "b3", "b4", "b5", "b6", "b7", "b8", "b9", "ba", "bb",
                "bc", "c0", "c1", "c2", "c3", "c4", "c5", "c6", "c7", "c8", "c9", "ca", "cb", "cc",
                "100", "101", "102", "103", "104", "105", "106", "107", "108", "109", "10a", "10b",
                "10c", "110", "111", "112", "113", "114", "115", "116", "117", "118", "119", "11a",
                "11b", "11c", "120", "121", "122", "123", "124", "125", "126", "127", "128", "129",
                "12a", "12b", "12c", "130", "131", "132", "133", "134", "135", "136", "137", "138",
                "139", "13a", "13b", "13c", "140", "141", "142", "143", "144", "145", "146", "147",
                "148", "149", "14a", "14b", "14c", "150", "151", "152", "153", "154", "155", "156",
                "157", "158", "159", "15a", "15b", "15c", "160", "161", "162", "163", "164", "165",
                "166", "167", "168",
            );
        }

        #[test]
        fn test_r14() {
            b!(
                14, "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "a", "b", "c", "d", "10",
                "11", "12", "13", "14", "15", "16", "17", "18", "19", "1a", "1b", "1c", "1d", "20",
                "21", "22", "23", "24", "25", "26", "27", "28", "29", "2a", "2b", "2c", "2d", "30",
                "31", "32", "33", "34", "35", "36", "37", "38", "39", "3a", "3b", "3c", "3d", "40",
                "41", "42", "43", "44", "45", "46", "47", "48", "49", "4a", "4b", "4c", "4d", "50",
                "51", "52", "53", "54", "55", "56", "57", "58", "59", "5a", "5b", "5c", "5d", "60",
                "61", "62", "63", "64", "65", "66", "67", "68", "69", "6a", "6b", "6c", "6d", "70",
                "71", "72", "73", "74", "75", "76", "77", "78", "79", "7a", "7b", "7c", "7d", "80",
                "81", "82", "83", "84", "85", "86", "87", "88", "89", "8a", "8b", "8c", "8d", "90",
                "91", "92", "93", "94", "95", "96", "97", "98", "99", "9a", "9b", "9c", "9d", "a0",
                "a1", "a2", "a3", "a4", "a5", "a6", "a7", "a8", "a9", "aa", "ab", "ac", "ad", "b0",
                "b1", "b2", "b3", "b4", "b5", "b6", "b7", "b8", "b9", "ba", "bb", "bc", "bd", "c0",
                "c1", "c2", "c3", "c4", "c5", "c6", "c7", "c8", "c9", "ca", "cb", "cc", "cd", "d0",
                "d1", "d2", "d3", "d4", "d5", "d6", "d7", "d8", "d9", "da", "db", "dc", "dd",
                "100", "101", "102", "103", "104", "105", "106", "107", "108", "109", "10a", "10b",
                "10c", "10d", "110", "111", "112", "113", "114", "115", "116", "117", "118", "119",
                "11a", "11b", "11c", "11d", "120", "121", "122", "123", "124", "125", "126", "127",
                "128", "129", "12a", "12b", "12c", "12d", "130", "131", "132", "133", "134", "135",
                "136", "137", "138", "139", "13a", "13b", "13c", "13d", "140", "141", "142", "143",
            );
        }

        #[test]
        fn test_r15() {
            b!(
                15, "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "a", "b", "c", "d", "e",
                "10", "11", "12", "13", "14", "15", "16", "17", "18", "19", "1a", "1b", "1c", "1d",
                "1e", "20", "21", "22", "23", "24", "25", "26", "27", "28", "29", "2a", "2b", "2c",
                "2d", "2e", "30", "31", "32", "33", "34", "35", "36", "37", "38", "39", "3a", "3b",
                "3c", "3d", "3e", "40", "41", "42", "43", "44", "45", "46", "47", "48", "49", "4a",
                "4b", "4c", "4d", "4e", "50", "51", "52", "53", "54", "55", "56", "57", "58", "59",
                "5a", "5b", "5c", "5d", "5e", "60", "61", "62", "63", "64", "65", "66", "67", "68",
                "69", "6a", "6b", "6c", "6d", "6e", "70", "71", "72", "73", "74", "75", "76", "77",
                "78", "79", "7a", "7b", "7c", "7d", "7e", "80", "81", "82", "83", "84", "85", "86",
                "87", "88", "89", "8a", "8b", "8c", "8d", "8e", "90", "91", "92", "93", "94", "95",
                "96", "97", "98", "99", "9a", "9b", "9c", "9d", "9e", "a0", "a1", "a2", "a3", "a4",
                "a5", "a6", "a7", "a8", "a9", "aa", "ab", "ac", "ad", "ae", "b0", "b1", "b2", "b3",
                "b4", "b5", "b6", "b7", "b8", "b9", "ba", "bb", "bc", "bd", "be", "c0", "c1", "c2",
                "c3", "c4", "c5", "c6", "c7", "c8", "c9", "ca", "cb", "cc", "cd", "ce", "d0", "d1",
                "d2", "d3", "d4", "d5", "d6", "d7", "d8", "d9", "da", "db", "dc", "dd", "de", "e0",
                "e1", "e2", "e3", "e4", "e5", "e6", "e7", "e8", "e9", "ea", "eb", "ec", "ed", "ee",
                "100", "101", "102", "103", "104", "105", "106", "107", "108", "109", "10a", "10b",
                "10c", "10d", "10e", "110", "111", "112", "113", "114", "115", "116", "117", "118",
                "119", "11a", "11b", "11c", "11d", "11e", "120",
            );
        }

        #[test]
        fn test_r16() {
            for i in 0..=255 {
                let mut buf = [0u8; 2];
                let result = u8::encode(i, EncodeRadix::P16, &mut buf);
                assert_eq!(result, format!("{i:x}"));
            }
        }

        #[test]
        fn test_r17() {
            b!(
                17, "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "a", "b", "c", "d", "e", "f",
                "g", "10", "11", "12", "13", "14", "15", "16", "17", "18", "19", "1a", "1b", "1c",
                "1d", "1e", "1f", "1g", "20", "21", "22", "23", "24", "25", "26", "27", "28", "29",
                "2a", "2b", "2c", "2d", "2e", "2f", "2g", "30", "31", "32", "33", "34", "35", "36",
                "37", "38", "39", "3a", "3b", "3c", "3d", "3e", "3f", "3g", "40", "41", "42", "43",
                "44", "45", "46", "47", "48", "49", "4a", "4b", "4c", "4d", "4e", "4f", "4g", "50",
                "51", "52", "53", "54", "55", "56", "57", "58", "59", "5a", "5b", "5c", "5d", "5e",
                "5f", "5g", "60", "61", "62", "63", "64", "65", "66", "67", "68", "69", "6a", "6b",
                "6c", "6d", "6e", "6f", "6g", "70", "71", "72", "73", "74", "75", "76", "77", "78",
                "79", "7a", "7b", "7c", "7d", "7e", "7f", "7g", "80", "81", "82", "83", "84", "85",
                "86", "87", "88", "89", "8a", "8b", "8c", "8d", "8e", "8f", "8g", "90", "91", "92",
                "93", "94", "95", "96", "97", "98", "99", "9a", "9b", "9c", "9d", "9e", "9f", "9g",
                "a0", "a1", "a2", "a3", "a4", "a5", "a6", "a7", "a8", "a9", "aa", "ab", "ac", "ad",
                "ae", "af", "ag", "b0", "b1", "b2", "b3", "b4", "b5", "b6", "b7", "b8", "b9", "ba",
                "bb", "bc", "bd", "be", "bf", "bg", "c0", "c1", "c2", "c3", "c4", "c5", "c6", "c7",
                "c8", "c9", "ca", "cb", "cc", "cd", "ce", "cf", "cg", "d0", "d1", "d2", "d3", "d4",
                "d5", "d6", "d7", "d8", "d9", "da", "db", "dc", "dd", "de", "df", "dg", "e0", "e1",
                "e2", "e3", "e4", "e5", "e6", "e7", "e8", "e9", "ea", "eb", "ec", "ed", "ee", "ef",
                "eg", "f0",
            );
        }

        #[test]
        fn test_r36() {
            b!(
                36, "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "a", "b", "c", "d", "e", "f",
                "g", "h", "i", "j", "k", "l", "m", "n", "o", "p", "q", "r", "s", "t", "u", "v",
                "w", "x", "y", "z", "10", "11", "12", "13", "14", "15", "16", "17", "18", "19",
                "1a", "1b", "1c", "1d", "1e", "1f", "1g", "1h", "1i", "1j", "1k", "1l", "1m", "1n",
                "1o", "1p", "1q", "1r", "1s", "1t", "1u", "1v", "1w", "1x", "1y", "1z", "20", "21",
                "22", "23", "24", "25", "26", "27", "28", "29", "2a", "2b", "2c", "2d", "2e", "2f",
                "2g", "2h", "2i", "2j", "2k", "2l", "2m", "2n", "2o", "2p", "2q", "2r", "2s", "2t",
                "2u", "2v", "2w", "2x", "2y", "2z", "30", "31", "32", "33", "34", "35", "36", "37",
                "38", "39", "3a", "3b", "3c", "3d", "3e", "3f", "3g", "3h", "3i", "3j", "3k", "3l",
                "3m", "3n", "3o", "3p", "3q", "3r", "3s", "3t", "3u", "3v", "3w", "3x", "3y", "3z",
                "40", "41", "42", "43", "44", "45", "46", "47", "48", "49", "4a", "4b", "4c", "4d",
                "4e", "4f", "4g", "4h", "4i", "4j", "4k", "4l", "4m", "4n", "4o", "4p", "4q", "4r",
                "4s", "4t", "4u", "4v", "4w", "4x", "4y", "4z", "50", "51", "52", "53", "54", "55",
                "56", "57", "58", "59", "5a", "5b", "5c", "5d", "5e", "5f", "5g", "5h", "5i", "5j",
                "5k", "5l", "5m", "5n", "5o", "5p", "5q", "5r", "5s", "5t", "5u", "5v", "5w", "5x",
                "5y", "5z", "60", "61", "62", "63", "64", "65", "66", "67", "68", "69", "6a", "6b",
                "6c", "6d", "6e", "6f", "6g", "6h", "6i", "6j", "6k", "6l", "6m", "6n", "6o", "6p",
                "6q", "6r", "6s", "6t", "6u", "6v", "6w", "6x", "6y", "6z", "70", "71", "72", "73",
            );
        }
    }

    #[test]
    fn test_digit_count_matches_bigint() {
        use num_bigint::BigUint;
        // less than min must be 1
        for bits in 0..DecodeRadix::MIN.as_inner() {
            for radix in DecodeRadix::MIN.as_inner()..=DecodeRadix::MAX.as_inner() {
                assert_eq!(DecodeRadix::try_from_inner(radix).unwrap().digits(bits), 1);
            }
        }
        // more than min must match 1 and upwards
        for bits in DecodeRadix::MIN.as_inner()..=255 {
            for radix in DecodeRadix::MIN.as_inner()..=DecodeRadix::MAX.as_inner() {
                assert_eq!(
                    DecodeRadix::try_from_inner(radix).unwrap().digits(bits) as usize,
                    (BigUint::new_const(2).pow(bits as _) - BigUint::new_const(1))
                        .to_str_radix(radix as _)
                        .len()
                );
            }
        }
    }
}
