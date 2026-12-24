//! One spelling for a function, whether the compiler's symbol or the language's own type name
//! was read. Type arguments and closures are left out.

pub fn plain(name: &str) -> String {
    match name.strip_prefix('<').and_then(|rest| Some((rest, closing(rest)?))) {
        Some((rest, end)) => {
            let (inside, after) = (&rest[..end], without_types(&rest[end + 1..]));
            match top_level_as(inside) {
                Some(at) => format!("<{} as {}>{after}", plain(&inside[..at]), plain(&inside[at + 4..])),
                None => plain(inside) + &after,
            }
        }
        None => without_types(name),
    }
}

/// The crate a plain name belongs to: that of the type, for a method of a trait.
pub fn home(name: &str) -> &str {
    let name = name.trim_start_matches(['<', '&', '*', '(', '[']);
    name.split("::").next().unwrap_or(name)
}

// Where the bracket that is already open closes. The one in `->` closes nothing.
fn closing(text: &str) -> Option<usize> {
    let (mut depth, mut last) = (1, ' ');
    for (at, sign) in text.char_indices() {
        match sign {
            '<' => depth += 1,
            '>' if last != '-' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return Some(at);
        }
        last = sign;
    }
    None
}

fn top_level_as(text: &str) -> Option<usize> {
    let mut depth = 0;
    for (at, sign) in text.char_indices() {
        match sign {
            '<' => depth += 1,
            '>' if !text[..at].ends_with('-') => depth -= 1,
            ' ' if depth == 0 && text[at..].starts_with(" as ") => return Some(at),
            _ => {}
        }
    }
    None
}

fn without_types(name: &str) -> String {
    let mut out = String::new();
    let mut rest = name;
    while let Some(at) = rest.find('<') {
        out.push_str(rest[..at].trim_end_matches("::"));
        match closing(&rest[at + 1..]) {
            Some(end) => rest = &rest[at + end + 2..],
            None => return out,
        }
    }
    out.push_str(rest);
    out.split("::").filter(|part| !part.starts_with('{')).collect::<Vec<_>>().join("::")
}

#[cfg(test)]
mod tests {
    use super::*;
    use pluck_rust::checks;

    #[checks(plain)]
    #[test]
    fn a_symbol_and_a_type_name_get_one_spelling() {
        for (symbol, type_name, name) in [
            ("shop::cart::total", "shop::cart::total", "shop::cart::total"),
            ("shop::cart::total::{closure#0}", "shop::cart::total", "shop::cart::total"),
            ("<shop::Cart>::add", "shop::Cart::add", "shop::Cart::add"),
            ("<shop::Pile<u32>>::push", "shop::Pile<u32>::push", "shop::Pile::push"),
            ("shop::biggest::<u32>", "shop::biggest<u32>", "shop::biggest"),
            ("shop::run::<fn(u8) -> u8>::{closure#0}", "shop::run<fn(u8) -> u8>", "shop::run"),
            (
                "<shop::Cart as shop::Price>::price",
                "<shop::Cart as shop::Price>::price",
                "<shop::Cart as shop::Price>::price",
            ),
            (
                "<shop::Cart as core::convert::From<shop::Pile<u8>>>::from",
                "<shop::Cart as core::convert::From<shop::Pile<u8>>>::from",
                "<shop::Cart as core::convert::From>::from",
            ),
        ] {
            assert_eq!(plain(symbol), name);
            assert_eq!(plain(type_name), name);
        }
    }

    #[checks(home)]
    #[test]
    fn a_name_belongs_to_the_crate_of_its_type() {
        assert_eq!(home("shop::cart::total"), "shop");
        assert_eq!(home("<shop::Cart as core::fmt::Display>::fmt"), "shop");
        assert_eq!(home("<&shop::Cart as core::fmt::Display>::fmt"), "shop");
    }
}
