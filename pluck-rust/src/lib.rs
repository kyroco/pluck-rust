//! Names the function a test checks, on the line above the test.

use proc_macro::{Delimiter, Group, TokenStream, TokenTree};

/// `#[checks(cart::total)]` says which function a test is there to check.
///
/// The test doesn't compile if there is no such function. Under `cargo pluck`, it fails if the
/// function never runs. Under plain `cargo test`, the label does nothing more.
///
/// A label names a function:
///
/// ```compile_fail
/// #[pluck_rust::checks()]
/// fn names_nothing() {}
/// ```
#[proc_macro_attribute]
pub fn checks(functions: TokenStream, test: TokenStream) -> TokenStream {
    if functions.is_empty() {
        return refuse("name the function this test checks, as in #[checks(cart::total)]");
    }
    let names: String =
        split(functions).iter().map(|path| format!("::std::any::type_name_of_val(&{path}),")).collect();
    label(test, "checks", "unlabeled", &format!("for name in [{names}] {{ write(\"L\", name); }}"))
}

/// `#[unlabeled("reads the config files")]` says why a test names no function, so that nobody has
/// to look again.
///
/// It takes a reason, and a test has either a reason or a label:
///
/// ```compile_fail
/// #[pluck_rust::unlabeled(" ")]
/// fn says_nothing() {}
/// ```
///
/// ```compile_fail
/// #[pluck_rust::unlabeled("calls nothing")]
/// #[pluck_rust::checks(str::len)]
/// fn says_both() {}
/// ```
#[proc_macro_attribute]
pub fn unlabeled(reason: TokenStream, test: TokenStream) -> TokenStream {
    let reason: Vec<TokenTree> = reason.into_iter().collect();
    match &reason[..] {
        [TokenTree::Literal(text)] if says_something(&text.to_string()) => {
            label(test, "unlabeled", "checks", &format!("write(\"R\", {text});"))
        }
        _ => refuse("say why this test names no function, as in #[unlabeled(\"reads the config files\")]"),
    }
}

fn says_something(literal: &str) -> bool {
    let text = literal.trim_start_matches('r').trim_matches('#');
    text.starts_with('"') && !text.trim_matches('"').trim().is_empty()
}

fn refuse(why: &str) -> TokenStream {
    format!("::std::compile_error!({why:?});").parse().unwrap()
}

// Adds a function that the test program runs as it starts, before any test. It writes the label
// down when `cargo pluck` asks for it, so nobody has to run the test to read its label.
//
// Rust wants the word `unsafe` for a place in the list of what runs at the start, since a program
// can go wrong before `main`. This one reads one variable, and does nothing more unless it is set.
fn label(test: TokenStream, me: &str, other: &str, write: &str) -> TokenStream {
    let mut tokens: Vec<TokenTree> = test.into_iter().collect();
    let name = tokens.windows(2).find_map(|pair| match pair {
        [TokenTree::Ident(word), TokenTree::Ident(name)] if word.to_string() == "fn" => {
            Some(name.to_string())
        }
        _ => None,
    });
    let body = match tokens.pop() {
        Some(TokenTree::Group(body)) if body.delimiter() == Delimiter::Brace => Some(body),
        _ => None,
    };
    let (Some(name), Some(body)) = (name, body) else {
        return refuse(&format!("#[{me}] goes above a test function"));
    };
    if tokens.iter().any(|token| is_attribute(token, other)) {
        return refuse("this test names a function, and says that it names none. Remove one of them");
    }

    let mut inside: TokenStream = format!(
        r#"const _: () = {{
            extern "C" fn register() {{
                let ::std::option::Option::Some(file) = ::std::env::var_os("PLUCK_LABELS") else {{ return }};
                let write = |kind: &str, what: &str| {{
                    use ::std::io::Write as _;
                    let what = what.replace(['\t', '\n', '\r'], " ");
                    let line = ::std::format!("{{}}::{name}\t{{kind}}\t{{what}}\t{{}}:{{}}\n",
                        ::std::module_path!(), ::std::file!(), ::std::line!());
                    ::std::fs::OpenOptions::new().append(true).create(true).open(&file)
                        .and_then(|mut file| file.write_all(line.as_bytes()))
                        .expect("pluck could not write down a label");
                }};
                {write}
            }}
            #[used]
            #[cfg_attr(target_vendor = "apple", unsafe(link_section = "__DATA,__mod_init_func"))]
            #[cfg_attr(all(unix, not(target_vendor = "apple")), unsafe(link_section = ".init_array"))]
            #[cfg_attr(windows, unsafe(link_section = ".CRT$XCU"))]
            static REGISTER: extern "C" fn() = register;
        }};"#
    )
    .parse()
    .unwrap();

    // The body is the last thing in a function, so nothing before it needs to be understood.
    inside.extend(body.stream());
    let mut new = Group::new(Delimiter::Brace, inside);
    new.set_span(body.span());
    tokens.push(new.into());
    tokens.into_iter().collect()
}

// `#[checks(...)]` and `#[pluck_rust::checks(...)]` are the same attribute.
fn is_attribute(token: &TokenTree, name: &str) -> bool {
    let TokenTree::Group(group) = token else { return false };
    group.delimiter() == Delimiter::Bracket
        && group
            .stream()
            .into_iter()
            .take_while(|part| !matches!(part, TokenTree::Group(_)))
            .last()
            .is_some_and(|last| last.to_string() == name)
}

// At the commas between functions, and not at those inside `a::<B, C>`.
fn split(functions: TokenStream) -> Vec<String> {
    let mut parts = vec![TokenStream::new()];
    let (mut depth, mut last) = (0, ' ');
    for token in functions {
        let sign = match &token {
            TokenTree::Punct(sign) => sign.as_char(),
            _ => ' ',
        };
        match sign {
            '<' => depth += 1,
            '>' if last != '-' => depth -= 1,
            _ => {}
        }
        last = sign;
        if sign == ',' && depth == 0 {
            parts.push(TokenStream::new());
        } else {
            parts.last_mut().unwrap().extend([token]);
        }
    }
    parts.iter().map(|part| part.to_string()).filter(|part| !part.is_empty()).collect()
}
