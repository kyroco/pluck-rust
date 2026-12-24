//! Names the function a test checks, on the line above the test.

use proc_macro::{Delimiter, Group, TokenStream, TokenTree};

/// `#[checks(cart::total)]` says which function a test is there to check.
///
/// The test doesn't compile if there is no such function. Under `cargo pluck`, it fails if the
/// function never runs. Under plain `cargo test`, the label does nothing more.
#[proc_macro_attribute]
pub fn checks(functions: TokenStream, test: TokenStream) -> TokenStream {
    if functions.is_empty() {
        return r#"compile_error!("name the function this test checks, as in #[checks(cart::total)]");"#
            .parse()
            .unwrap();
    }

    // Written so that a label with several functions is one tuple of one-line names.
    let label: TokenStream = format!(
        "{{ if let ::std::option::Option::Some(file) = ::std::env::var_os(\"PLUCK_LABELS\") {{ \
            for name in [{}] {{ \
                use ::std::io::Write as _; \
                let mut file = ::std::fs::OpenOptions::new().append(true).create(true)\
                    .open(&file).expect(\"pluck could not write down a label\"); \
                ::std::writeln!(file, \"{{name}}\\t{{}}:{{}}\", ::std::file!(), ::std::line!()).expect(\"pluck could not write down a label\"); \
            }} }} }}",
        split(functions)
            .iter()
            .map(|path| format!("::std::any::type_name_of_val(&{path}),"))
            .collect::<String>()
    )
    .parse()
    .unwrap();

    // The body is the last thing in a function, so nothing before it needs to be understood.
    let mut tokens: Vec<TokenTree> = test.into_iter().collect();
    match tokens.pop() {
        Some(TokenTree::Group(body)) if body.delimiter() == Delimiter::Brace => {
            let mut inside = label;
            inside.extend(body.stream());
            let mut new = Group::new(Delimiter::Brace, inside);
            new.set_span(body.span());
            tokens.push(new.into());
            tokens.into_iter().collect()
        }
        _ => r##"compile_error!("#[checks] goes above a test function");"##.parse().unwrap(),
    }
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
