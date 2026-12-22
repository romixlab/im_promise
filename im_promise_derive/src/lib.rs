//! The derive macro of `im_promise`; use it through that crate's `derive` feature.

use proc_macro2::{Span, TokenStream, TokenTree};
use quote::{ToTokens, quote, quote_spanned};
use syn::spanned::Spanned;
use syn::{Data, DeriveInput, Error, Field, Index, LitStr, Result};

/// Gives a struct the status of each promise and follow in its fields.
///
/// - A field whose type names `Promise` or `Follow`, alone or in an array, `Vec`, `Option`, `Box` or map, is always
///   walked; when its status cannot be shown, the struct does not compile.
/// - Any other field is walked when its type implements `Statuses` (a nested struct that derives it, a type alias of a
///   promise) and left out when it does not.
/// - `#[status(skip)]` leaves a field out, `#[status(rename = "...")]` shows it under another name.
#[proc_macro_derive(Statuses, attributes(status))]
pub fn derive_statuses(input: proc_macro::TokenStream) -> proc_macro::TokenStream {
    let input = syn::parse_macro_input!(input as DeriveInput);
    expand(&input)
        .unwrap_or_else(Error::into_compile_error)
        .into()
}

fn expand(input: &DeriveInput) -> Result<TokenStream> {
    let Data::Struct(data) = &input.data else {
        return Err(Error::new(
            input.ident.span(),
            "Statuses can be derived for structs only",
        ));
    };
    let mut walks = Vec::new();
    for (index, field) in data.fields.iter().enumerate() {
        walks.extend(walk(index, field)?);
    }
    let name = &input.ident;
    let (generics, arguments, bounds) = input.generics.split_for_impl();
    Ok(quote! {
        #[automatically_derived]
        impl #generics ::im_promise::Statuses for #name #arguments #bounds {
            fn for_each_status(
                &mut self,
                path: &::im_promise::Path<'_>,
                visit: &mut dyn ::core::ops::FnMut(&::im_promise::Path<'_>, &::im_promise::Status<'_>),
            ) {
                #(#walks)*
            }
        }
    })
}

/// The statement that walks `field`, `None` when it is skipped.
fn walk(index: usize, field: &Field) -> Result<Option<TokenStream>> {
    let options = Options::of(field)?;
    if options.skip {
        return Ok(None);
    }
    let member = match &field.ident {
        Some(ident) => ident.to_token_stream(),
        None => Index::from(index).to_token_stream(),
    };
    let shown = options.rename.unwrap_or_else(|| match &field.ident {
        Some(ident) => ident.to_string().trim_start_matches("r#").to_owned(),
        None => index.to_string(),
    });
    let ty = &field.ty;
    Ok(Some(if names_a_handle(ty.to_token_stream()) {
        quote_spanned! {ty.span()=>
            <#ty as ::im_promise::Statuses>::for_each_status(&mut self.#member, &path.field(#shown), visit);
        }
    } else {
        quote! {
            {
                use ::im_promise::derive_support::{Other as _, Walked as _};
                (&mut ::im_promise::derive_support::Probe(&mut self.#member)).walk(&path.field(#shown), visit);
            }
        }
    }))
}

/// Whether a type is written with `Promise` or `Follow` in it.
fn names_a_handle(ty: TokenStream) -> bool {
    ty.into_iter().any(|token| match token {
        TokenTree::Ident(ident) => ident == "Promise" || ident == "Follow",
        TokenTree::Group(group) => names_a_handle(group.stream()),
        TokenTree::Punct(_) | TokenTree::Literal(_) => false,
    })
}

/// What `#[status(...)]` says of a field.
#[derive(Default)]
struct Options {
    skip: bool,
    rename: Option<String>,
}

impl Options {
    fn of(field: &Field) -> Result<Self> {
        let mut options = Self::default();
        let mut at = Span::call_site();
        for attribute in &field.attrs {
            if !attribute.path().is_ident("status") {
                continue;
            }
            at = attribute.span();
            attribute.parse_nested_meta(|meta| {
                if meta.path.is_ident("skip") {
                    options.skip = true;
                    Ok(())
                } else if meta.path.is_ident("rename") {
                    options.rename = Some(meta.value()?.parse::<LitStr>()?.value());
                    Ok(())
                } else {
                    Err(meta.error("expected `skip` or `rename = \"...\"`"))
                }
            })?;
        }
        if options.skip && options.rename.is_some() {
            return Err(Error::new(at, "a skipped field has no name to change"));
        }
        Ok(options)
    }
}
