use std::fs;
use std::path::Path;

use proc_macro2::{Delimiter, TokenStream, TokenTree};

fn is_colon(token: Option<&TokenTree>) -> bool {
    matches!(token, Some(TokenTree::Punct(punctuation)) if punctuation.as_char() == ':')
}

fn type_module(token: &TokenTree) -> bool {
    match token {
        TokenTree::Ident(name) => {
            matches!(name.to_string().as_str(), "model" | "results" | "geometry")
        }
        TokenTree::Group(group) if group.delimiter() == Delimiter::Brace => group
            .stream()
            .into_iter()
            .collect::<Vec<_>>()
            .split(|token| matches!(token, TokenTree::Punct(p) if p.as_char() == ','))
            .all(|item| item.first().is_none_or(type_module)),
        _ => false,
    }
}

fn uses_only_solver_types(tokens: TokenStream) -> bool {
    let tokens: Vec<_> = tokens.into_iter().collect();
    tokens.iter().enumerate().all(|(i, token)| match token {
        TokenTree::Ident(name) if name == "osab_solver" => {
            is_colon(tokens.get(i + 1))
                && is_colon(tokens.get(i + 2))
                && tokens.get(i + 3).is_some_and(type_module)
        }
        TokenTree::Group(group) => uses_only_solver_types(group.stream()),
        _ => true,
    })
}

fn check_source(dir: &Path) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            check_source(&path);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            let tokens = fs::read_to_string(&path).unwrap().parse().unwrap();
            assert!(
                uses_only_solver_types(tokens),
                "{} uses the solver outside model, results or geometry",
                path.display()
            );
        }
    }
}

#[test]
fn design_uses_only_solver_type_modules() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    check_source(&source);
    assert!(uses_only_solver_types(
        "use osab_solver::{model::Model, results::Results, geometry};"
            .parse()
            .unwrap()
    ));
    assert!(!uses_only_solver_types(
        "use osab_solver::{model, analyze};".parse().unwrap()
    ));
}
