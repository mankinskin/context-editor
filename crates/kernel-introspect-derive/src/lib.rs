//! Proc-macros `#[derive(Inspectable)]` and `#[derive(InspectEnum)]` for
//! `kernel-introspect`.

use proc_macro::TokenStream;
use proc_macro2::{
    Ident,
    Span,
    TokenStream as TokenStream2,
};
use quote::quote;
use syn::{
    parse_macro_input,
    Attribute,
    Data,
    DeriveInput,
    Expr,
    Fields,
    Lit,
    LitBool,
    LitStr,
    Meta,
    Path,
};

/// Extract trimmed `///` doc comments from attributes, joined with a single space.
fn extract_doc_comment(attrs: &[Attribute]) -> String {
    let mut lines = Vec::new();
    for attr in attrs {
        if !attr.path().is_ident("doc") {
            continue;
        }
        if let Meta::NameValue(nv) = &attr.meta {
            if let Expr::Lit(expr_lit) = &nv.value {
                if let Lit::Str(s) = &expr_lit.lit {
                    let trimmed = s.value().trim().to_string();
                    if !trimmed.is_empty() {
                        lines.push(trimmed);
                    }
                }
            }
        }
    }
    lines.join(" ")
}

fn to_snake_case(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
    for (i, ch) in s.chars().enumerate() {
        if ch.is_uppercase() {
            if i > 0 {
                out.push('_');
            }
            for lc in ch.to_lowercase() {
                out.push(lc);
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn to_title_case(snake: &str) -> String {
    snake
        .split('_')
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => {
                    let mut word = String::new();
                    for uc in first.to_uppercase() {
                        word.push(uc);
                    }
                    word.push_str(chars.as_str());
                    word
                },
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn parse_numeric_f32(expr: &Expr) -> syn::Result<f32> {
    match expr {
        Expr::Lit(expr_lit) => match &expr_lit.lit {
            Lit::Float(f) => f.base10_parse::<f32>(),
            Lit::Int(i) => i.base10_parse::<i64>().map(|v| v as f32),
            _ => Err(syn::Error::new_spanned(expr, "expected numeric literal")),
        },
        Expr::Unary(u) if matches!(u.op, syn::UnOp::Neg(_)) => {
            parse_numeric_f32(&u.expr).map(|v| -v)
        },
        _ => Err(syn::Error::new_spanned(expr, "expected numeric literal")),
    }
}

fn parse_numeric_i32(expr: &Expr) -> syn::Result<i32> {
    match expr {
        Expr::Lit(expr_lit) => match &expr_lit.lit {
            Lit::Int(i) => i.base10_parse::<i32>(),
            Lit::Float(f) => f.base10_parse::<f32>().map(|v| v as i32),
            _ => Err(syn::Error::new_spanned(expr, "expected integer literal")),
        },
        Expr::Unary(u) if matches!(u.op, syn::UnOp::Neg(_)) => {
            parse_numeric_i32(&u.expr).map(|v| -v)
        },
        _ => Err(syn::Error::new_spanned(expr, "expected integer literal")),
    }
}

#[derive(Default)]
struct StructInspectAttrs {
    id: Option<String>,
    title: Option<String>,
    default_open: Option<bool>,
}

fn parse_struct_attrs(attrs: &[Attribute]) -> syn::Result<StructInspectAttrs> {
    let mut out = StructInspectAttrs::default();
    for attr in attrs {
        if !attr.path().is_ident("inspect") {
            continue;
        }
        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("id") {
                let s: LitStr = meta.value()?.parse()?;
                out.id = Some(s.value());
                Ok(())
            } else if meta.path.is_ident("title") {
                let s: LitStr = meta.value()?.parse()?;
                out.title = Some(s.value());
                Ok(())
            } else if meta.path.is_ident("default_open") {
                let b: LitBool = meta.value()?.parse()?;
                out.default_open = Some(b.value());
                Ok(())
            } else {
                Err(meta.error("unsupported struct-level #[inspect(...)] attribute"))
            }
        })?;
    }
    Ok(out)
}

#[derive(Default)]
struct FieldInspectAttrs {
    skip: bool,
    read_only: bool,
    nested: bool,
    label: Option<String>,
    desc: Option<String>,
    with_adapter: Option<Path>,
    slider: Option<(f32, f32, f32)>,
    range: Option<(f32, f32, f32, i32, i32, i32)>,
    step: Option<f32>,
}

fn parse_field_attrs(attrs: &[Attribute]) -> syn::Result<FieldInspectAttrs> {
    let mut out = FieldInspectAttrs::default();
    for attr in attrs {
        if !attr.path().is_ident("inspect") {
            continue;
        }
        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("skip") {
                out.skip = true;
                Ok(())
            } else if meta.path.is_ident("read_only") {
                out.read_only = true;
                Ok(())
            } else if meta.path.is_ident("nested") {
                out.nested = true;
                Ok(())
            } else if meta.path.is_ident("label") {
                let s: LitStr = meta.value()?.parse()?;
                out.label = Some(s.value());
                Ok(())
            } else if meta.path.is_ident("desc") {
                let s: LitStr = meta.value()?.parse()?;
                out.desc = Some(s.value());
                Ok(())
            } else if meta.path.is_ident("with") {
                let s: LitStr = meta.value()?.parse()?;
                let path: Path = syn::parse_str(&s.value())?;
                out.with_adapter = Some(path);
                Ok(())
            } else if meta.path.is_ident("step") {
                let expr: Expr = meta.value()?.parse()?;
                out.step = Some(parse_numeric_f32(&expr)?);
                Ok(())
            } else if meta.path.is_ident("slider") {
                let mut min = 0.0_f32;
                let mut max = 1.0_f32;
                let mut step = 0.05_f32;
                meta.parse_nested_meta(|nested| {
                    let expr: Expr = nested.value()?.parse()?;
                    if nested.path.is_ident("min") {
                        min = parse_numeric_f32(&expr)?;
                    } else if nested.path.is_ident("max") {
                        max = parse_numeric_f32(&expr)?;
                    } else if nested.path.is_ident("step") {
                        step = parse_numeric_f32(&expr)?;
                    } else {
                        return Err(nested.error("expected min, max, or step"));
                    }
                    Ok(())
                })?;
                out.slider = Some((min, max, step));
                Ok(())
            } else if meta.path.is_ident("range") {
                let mut min_f = 0.0_f32;
                let mut max_f = 100.0_f32;
                let mut step_f = 1.0_f32;
                let mut min_i = 0_i32;
                let mut max_i = 100_i32;
                let mut step_i = 1_i32;
                meta.parse_nested_meta(|nested| {
                    let expr: Expr = nested.value()?.parse()?;
                    if nested.path.is_ident("min") {
                        min_f = parse_numeric_f32(&expr)?;
                        min_i = parse_numeric_i32(&expr)?;
                    } else if nested.path.is_ident("max") {
                        max_f = parse_numeric_f32(&expr)?;
                        max_i = parse_numeric_i32(&expr)?;
                    } else if nested.path.is_ident("step") {
                        step_f = parse_numeric_f32(&expr)?;
                        step_i = parse_numeric_i32(&expr)?;
                    } else {
                        return Err(nested.error("expected min, max, or step"));
                    }
                    Ok(())
                })?;
                out.range = Some((min_f, max_f, step_f, min_i, max_i, step_i));
                Ok(())
            } else {
                Err(meta.error("unsupported field-level #[inspect(...)] attribute"))
            }
        })?;
    }
    Ok(out)
}

/// Derive `kernel_introspect::Inspectable` on a struct with named fields.
///
/// Every non-skipped field MUST carry a `///` doc comment or `#[inspect(desc = "...")]`
/// so tooltips are never silently missing.
#[proc_macro_derive(Inspectable, attributes(inspect))]
pub fn derive_inspectable(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    match expand_inspectable(&input) {
        Ok(ts) => ts.into(),
        Err(err) => err.to_compile_error().into(),
    }
}

fn expand_inspectable(input: &DeriveInput) -> syn::Result<TokenStream2> {
    let struct_ident = &input.ident;
    let struct_attrs = parse_struct_attrs(&input.attrs)?;

    let section_id = struct_attrs
        .id
        .unwrap_or_else(|| to_snake_case(&struct_ident.to_string()));
    let section_title = struct_attrs
        .title
        .unwrap_or_else(|| to_title_case(&section_id));
    let default_open = struct_attrs.default_open.unwrap_or(true);

    let named_fields = match &input.data {
        Data::Struct(s) => match &s.fields {
            Fields::Named(f) => &f.named,
            _ => {
                return Err(syn::Error::new_spanned(
                    struct_ident,
                    "#[derive(Inspectable)] only supports structs with named fields",
                ));
            },
        },
        _ => {
            return Err(syn::Error::new_spanned(
                struct_ident,
                "#[derive(Inspectable)] only supports structs",
            ));
        },
    };

    let mut field_consts = Vec::new();
    let mut schema_field_refs = Vec::new();
    let mut snapshot_stmts = Vec::new();
    let mut apply_arms = Vec::new();

    for field in named_fields {
        let field_ident = field.ident.as_ref().expect("named field");
        let field_name = field_ident.to_string();
        let field_ty = &field.ty;
        let attrs = parse_field_attrs(&field.attrs)?;

        if attrs.skip {
            continue;
        }

        let doc = extract_doc_comment(&field.attrs);
        let tooltip = match attrs.desc {
            Some(d) if !d.trim().is_empty() => d,
            _ if !doc.is_empty() => doc,
            _ => {
                return Err(syn::Error::new_spanned(
                    field_ident,
                    format!(
                        "Field `{field_name}` must have a /// doc comment or #[inspect(desc = \"...\")]"
                    ),
                ));
            },
        };

        let label = attrs.label.unwrap_or_else(|| to_title_case(&field_name));
        let const_name = Ident::new(
            &format!("FIELD_{}", field_name.to_uppercase()),
            Span::call_site(),
        );

        field_consts.push(quote! {
            pub const #const_name: ::kernel_introspect::FieldRef = ::kernel_introspect::FieldRef {
                section: #section_id,
                field: #field_name,
            };
        });
        schema_field_refs.push(quote! { Self::#const_name });

        let meta_expr = {
            let read_only = attrs.read_only;
            let slider_expr = match attrs.slider {
                Some((min, max, step)) => quote! { Some((#min, #max, #step)) },
                None => quote! { None },
            };
            let range_f_expr = match attrs.range {
                Some((min, max, step, _, _, _)) => quote! { Some((#min, #max, #step)) },
                None => quote! { None },
            };
            let range_i_expr = match attrs.range {
                Some((_, _, _, min, max, step)) => quote! { Some((#min, #max, #step)) },
                None => quote! { None },
            };
            let step_expr = match attrs.step {
                Some(s) => quote! { Some(#s) },
                None => quote! { None },
            };
            quote! {
                ::kernel_introspect::FieldMeta {
                    read_only: #read_only,
                    slider: #slider_expr,
                    range_f32: #range_f_expr,
                    range_i32: #range_i_expr,
                    step: #step_expr,
                }
            }
        };

        if attrs.nested {
            snapshot_stmts.push(quote! {
                for mut sub in ::kernel_introspect::Inspectable::snapshot_fields(&self.#field_ident) {
                    sub.id = format!("{}.{}", #field_name, sub.id);
                    fields.push(sub);
                }
            });
            if !attrs.read_only {
                let prefix = format!("{field_name}.");
                apply_arms.push(quote! {
                    if let Some(sub_id) = field_id.strip_prefix(#prefix) {
                        return ::kernel_introspect::Inspectable::apply_field(&mut self.#field_ident, sub_id, value);
                    }
                });
            }
        } else if let Some(adapter) = attrs.with_adapter {
            snapshot_stmts.push(quote! {
                {
                    let __meta = #meta_expr;
                    fields.push(::kernel_introspect::InspectorField {
                        id: #field_name.to_string(),
                        label: #label.to_string(),
                        tooltip: #tooltip.to_string(),
                        kind: #adapter::field_kind(&__meta),
                        value: #adapter::to_inspector_value(&self.#field_ident),
                    });
                }
            });
            if !attrs.read_only {
                apply_arms.push(quote! {
                    if field_id == #field_name {
                        return #adapter::apply_inspector_value(&mut self.#field_ident, value);
                    }
                });
            }
        } else if attrs.read_only {
            snapshot_stmts.push(quote! {
                {
                    fields.push(::kernel_introspect::InspectorField {
                        id: #field_name.to_string(),
                        label: #label.to_string(),
                        tooltip: #tooltip.to_string(),
                        kind: ::kernel_introspect::InspectorFieldKind::ReadOnlyBadge,
                        value: ::kernel_introspect::InspectorValue::ReadOnly(
                            <#field_ty as ::kernel_introspect::InspectValue>::format_read_only(&self.#field_ident)
                        ),
                    });
                }
            });
        } else {
            snapshot_stmts.push(quote! {
                {
                    let __meta = #meta_expr;
                    fields.push(::kernel_introspect::InspectorField {
                        id: #field_name.to_string(),
                        label: #label.to_string(),
                        tooltip: #tooltip.to_string(),
                        kind: <#field_ty as ::kernel_introspect::InspectValue>::field_kind(&__meta),
                        value: <#field_ty as ::kernel_introspect::InspectValue>::to_inspector_value(&self.#field_ident),
                    });
                }
            });
            apply_arms.push(quote! {
                if field_id == #field_name {
                    return <#field_ty as ::kernel_introspect::InspectValue>::apply_inspector_value(&mut self.#field_ident, value);
                }
            });
        }
    }

    let (impl_generics, ty_generics, where_clause) = input.generics.split_for_impl();

    Ok(quote! {
        impl #impl_generics #struct_ident #ty_generics #where_clause {
            #(#field_consts)*
        }

        impl #impl_generics ::kernel_introspect::Inspectable for #struct_ident #ty_generics #where_clause {
            const SCHEMA: ::kernel_introspect::SectionSchema = ::kernel_introspect::SectionSchema {
                id: #section_id,
                title: #section_title,
                default_open: #default_open,
                fields: &[#(#schema_field_refs),*],
            };

            fn snapshot_fields(&self) -> Vec<::kernel_introspect::InspectorField> {
                let mut fields = Vec::new();
                #(#snapshot_stmts)*
                fields
            }

            fn apply_field(
                &mut self,
                field_id: &str,
                value: &::kernel_introspect::InspectorValue,
            ) -> bool {
                #(#apply_arms)*
                false
            }
        }
    })
}

/// Derive `kernel_introspect::InspectEnum` and `kernel_introspect::InspectValue`
/// on a unit-only enum.
#[proc_macro_derive(InspectEnum, attributes(inspect))]
pub fn derive_inspect_enum(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    match expand_inspect_enum(&input) {
        Ok(ts) => ts.into(),
        Err(err) => err.to_compile_error().into(),
    }
}

fn expand_inspect_enum(input: &DeriveInput) -> syn::Result<TokenStream2> {
    let enum_ident = &input.ident;
    let variants = match &input.data {
        Data::Enum(e) => &e.variants,
        _ => {
            return Err(syn::Error::new_spanned(
                enum_ident,
                "#[derive(InspectEnum)] only supports enums",
            ));
        },
    };

    let mut variant_entries = Vec::new();
    let mut to_label_arms = Vec::new();
    let mut from_label_arms = Vec::new();

    for variant in variants {
        if !matches!(variant.fields, Fields::Unit) {
            return Err(syn::Error::new_spanned(
                variant,
                "#[derive(InspectEnum)] only supports unit variants (no payloads)",
            ));
        }

        let v_ident = &variant.ident;
        let mut label = v_ident.to_string();
        let mut desc = extract_doc_comment(&variant.attrs);

        for attr in &variant.attrs {
            if !attr.path().is_ident("inspect") {
                continue;
            }
            attr.parse_nested_meta(|meta| {
                if meta.path.is_ident("label") {
                    let s: LitStr = meta.value()?.parse()?;
                    label = s.value();
                    Ok(())
                } else if meta.path.is_ident("desc") {
                    let s: LitStr = meta.value()?.parse()?;
                    desc = s.value();
                    Ok(())
                } else {
                    Err(meta.error("unsupported variant-level #[inspect(...)] attribute"))
                }
            })?;
        }

        variant_entries.push(quote! { (#label, #desc) });
        to_label_arms.push(quote! { Self::#v_ident => #label });
        from_label_arms.push(quote! { #label => Some(Self::#v_ident) });
    }

    Ok(quote! {
        impl ::kernel_introspect::InspectEnum for #enum_ident {
            const VARIANTS: &'static [(&'static str, &'static str)] = &[
                #(#variant_entries),*
            ];

            fn variant_label(self) -> &'static str {
                match self {
                    #(#to_label_arms),*
                }
            }

            fn from_variant_label(label: &str) -> Option<Self> {
                match label {
                    #(#from_label_arms,)*
                    _ => None,
                }
            }
        }

        impl ::kernel_introspect::InspectValue for #enum_ident {
            fn field_kind(_meta: &::kernel_introspect::FieldMeta) -> ::kernel_introspect::InspectorFieldKind {
                ::kernel_introspect::InspectorFieldKind::Select {
                    options: <Self as ::kernel_introspect::InspectEnum>::VARIANTS
                        .iter()
                        .map(|(label, _)| (*label).to_string())
                        .collect(),
                }
            }

            fn to_inspector_value(&self) -> ::kernel_introspect::InspectorValue {
                ::kernel_introspect::InspectorValue::Enum(
                    <Self as ::kernel_introspect::InspectEnum>::variant_label(*self).to_string()
                )
            }

            fn apply_inspector_value(&mut self, value: &::kernel_introspect::InspectorValue) -> bool {
                if let ::kernel_introspect::InspectorValue::Enum(label) = value {
                    if let Some(parsed) = <Self as ::kernel_introspect::InspectEnum>::from_variant_label(label) {
                        *self = parsed;
                        return true;
                    }
                }
                false
            }
        }
    })
}
