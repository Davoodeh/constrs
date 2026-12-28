//! Holds the inner implementation of the values.

use proc_macro::TokenStream;
use quote::{ToTokens, format_ident, quote};
use syn::parse::ParseStream;

pub(crate) fn i(input: TokenStream) -> TokenStream {
    let parser = |input: ParseStream| -> Result<_, syn::Error> {
        let attrs = input.call(syn::Attribute::parse_outer)?;
        let ref_ = input.parse::<Option<syn::Token![&]>>()?; // remove the and if any
        let mut_ = input.parse::<Option<syn::Token![mut]>>()?;
        let expr = input.parse::<syn::Expr>()?;
        let content;
        syn::bracketed!(content in input);
        let index = content.parse::<syn::Expr>()?;
        Ok((attrs, ref_, mut_, expr, index))
    };
    let (attrs, ref_, mut_, expr, index) = syn::parse_macro_input!(input with parser);

    let ident = format_ident!("__constrs_indexing_value");
    let prefix = quote! { ::constrs::slice:: };

    let f = match index {
        syn::Expr::Range(syn::ExprRange {
            attrs,
            start,
            limits,
            end,
        }) => {
            let start = start
                .map(ToTokens::into_token_stream)
                .unwrap_or(quote! { 0 });
            let end = end
                .map(ToTokens::into_token_stream)
                .unwrap_or(quote! { #ident.len() });
            let call = match (mut_, limits) {
                (None, syn::RangeLimits::HalfOpen(_)) => quote! {
                    #prefix range_get(#ident, #start, #end)
                },
                (None, syn::RangeLimits::Closed(_)) => quote! {
                    #prefix range_inclusive_get(#ident, #start, #end)
                },
                (Some(_), syn::RangeLimits::HalfOpen(_)) => quote! {
                    #prefix range_get_mut(#ident, #start, #end)
                },
                (Some(_), syn::RangeLimits::Closed(_)) => quote! {
                    #prefix range_inclusive_get_mut(#ident, #start, #end)
                },
            };
            quote! {
                #(#attrs)*
                #call
            }
        }
        i => quote! {
            #prefix get(#ident, #i)
        },
    };

    quote! {
        #(#attrs)*
        {
            let #ident = #ref_ #mut_ #expr;
            #f
        }
    }
    .into()
}
