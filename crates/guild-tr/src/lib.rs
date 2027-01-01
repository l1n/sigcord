//! `tr!`, `tr_n!` and `word!`: words people read, in their language
//! (docs/design/languages.md). Used through guild-core, which wraps each to
//! say where core is (`guild_core::tr!`); the English stands in the code
//! and is what's shown where a language has nothing better.
//!
//! ```text
//! tr!("Mark As Read")                    &'static str, in every language
//! tr!("Kick {name}")                     String; `name` from where it stands, as format! does
//! tr!("Kick {who}", who = m.name())
//! tr!("Message", in "a button")          told apart from another "Message"
//! tr_n!(n, "1 server", "{n} servers")    by how many: `n`, or `n = list.len()`
//! tr_n!(n, "{n} more")                   where English has one form for all
//! const X: Word = word!("Mark As Read")  for a const or a table; X.text() says it
//! ```
//!
//! In English they come to the literal, or to `format!` of it. Checked as
//! it compiles: parts are plain names, each given and each used, and no
//! phrase starts or ends with a space (it's glued to another then, which
//! no other language can follow).

mod text;

use proc_macro::{Delimiter, Group, Literal, Span, TokenStream, TokenTree};

struct Bad(String, Span);
type Res<T> = Result<T, Bad>;

struct Phrase {
    text: String,
    literal: Literal,
}

/// What's in the brackets, once read.
#[derive(Default)]
struct Call {
    phrases: Vec<Phrase>,
    context: String,
    /// Each `name = value`, and each name alone.
    given: Vec<(String, TokenStream, Span)>,
}

fn ident(t: &TokenTree) -> Option<String> {
    match t {
        TokenTree::Ident(i) => Some(i.to_string()),
        _ => None,
    }
}

fn is(t: Option<&TokenTree>, c: char) -> bool {
    matches!(t, Some(TokenTree::Punct(p)) if p.as_char() == c)
}

/// A string literal, out of the invisible brackets macros put round one.
fn string(tokens: &[TokenTree]) -> Option<(String, Literal)> {
    match tokens {
        [TokenTree::Literal(l)] => text::literal(&l.to_string()).map(|t| (t, l.clone())),
        [TokenTree::Group(g)] if g.delimiter() == Delimiter::None => string(&g.stream().into_iter().collect::<Vec<_>>()),
        _ => None,
    }
}

/// `($crate) ...`: core's path, and the rest.
fn core_and_rest(input: TokenStream) -> (TokenStream, TokenStream) {
    let mut it = input.into_iter();
    match it.next() {
        Some(TokenTree::Group(g)) => (g.stream(), it.collect()),
        _ => unreachable!("guild_core's wrapper says where core is"),
    }
}

fn read(input: TokenStream) -> Res<Call> {
    let mut call = Call::default();
    let tokens: Vec<TokenTree> = input.into_iter().collect();
    for arg in tokens.split(|t| is(Some(t), ',')).filter(|a| !a.is_empty()) {
        let span = arg[0].span();
        if let Some((text, literal)) = string(arg) {
            text::check(&text).map_err(|e| Bad(e, span))?;
            call.phrases.push(Phrase { text, literal });
        } else if ident(&arg[0]).as_deref() == Some("in") {
            let Some((context, _)) = string(&arg[1..]) else { return Err(Bad("`in` is followed by a string: what tells this phrase from another with the same English".into(), span)) };
            call.context = context;
        } else if let Some(name) = ident(&arg[0]) {
            let value = if arg.len() == 1 {
                TokenStream::from(arg[0].clone())
            } else if is(arg.get(1), '=') && arg.len() > 2 {
                arg[2..].iter().cloned().collect()
            } else {
                return Err(Bad("a part is `name` or `name = value`".into(), span));
            };
            call.given.push((name, value, span));
        } else {
            return Err(Bad("a phrase in quotes, `in \"…\"`, `name` or `name = value`".into(), span));
        }
    }
    Ok(call)
}

/// Every part a phrase names has a value: one that isn't given is a
/// variable where the phrase stands. Every value given is used.
fn values(call: &Call, count: Option<&str>) -> Res<Vec<(String, TokenStream)>> {
    let mut out: Vec<(String, TokenStream)> = vec![];
    for (name, value, span) in &call.given {
        if out.iter().any(|(n, _)| n == name) {
            return Err(Bad(format!("`{name}` is given twice"), *span));
        }
        if count != Some(name) && !call.phrases.iter().any(|p| text::parts(&p.text).contains(&name.as_str())) {
            return Err(Bad(format!("no phrase here has a {{{name}}}"), *span));
        }
        out.push((name.clone(), value.clone()));
    }
    for p in &call.phrases {
        for name in text::parts(&p.text) {
            if !out.iter().any(|(n, _)| n == name) {
                let i = proc_macro::Ident::new(name, p.literal.span());
                out.push((name.into(), TokenTree::Ident(i).into()));
            }
        }
    }
    Ok(out)
}

/// Rust from text, `$name` in it taken from `with`.
fn code(template: &str, with: &[(&str, TokenStream)]) -> TokenStream {
    fn fill(ts: TokenStream, with: &[(&str, TokenStream)]) -> TokenStream {
        let mut out = TokenStream::new();
        let mut it = ts.into_iter().peekable();
        while let Some(t) = it.next() {
            match t {
                TokenTree::Punct(p) if p.as_char() == '$' => {
                    let name = it.next().map(|t| t.to_string()).unwrap_or_default();
                    let (_, value) = with.iter().find(|(n, _)| *n == name).expect("named in the template");
                    out.extend(value.clone());
                }
                TokenTree::Group(g) => {
                    let mut filled = Group::new(g.delimiter(), fill(g.stream(), with));
                    filled.set_span(g.span());
                    out.extend([TokenTree::Group(filled)]);
                }
                t => out.extend([t]),
            }
        }
        out
    }
    fill(template.parse().expect("Rust"), with)
}

/// `format!` of `phrase` with the values it names, each in its variable.
fn formatted(phrase: &Phrase, vars: &[(String, String)]) -> TokenStream {
    let mut args = TokenStream::from(TokenTree::Literal(phrase.literal.clone()));
    for name in text::parts(&phrase.text) {
        let var = &vars.iter().find(|(n, _)| n == name).expect("every part has a value").1;
        args.extend(format!(", {name} = {var}").parse::<TokenStream>().expect("Rust"));
    }
    if text::parts(&phrase.text).is_empty() {
        return code("::std::string::String::from($text)", &[("text", args)]);
    }
    code("::std::format!($args)", &[("args", args)])
}

/// `match (&(a), &(b)) { (__0, __1) => BODY }`: each value once, in order.
fn bound(values: &[(String, TokenStream)], body: TokenStream) -> TokenStream {
    let (mut on, mut pattern) = (TokenStream::new(), TokenStream::new());
    for (i, (_, value)) in values.iter().enumerate() {
        on.extend(code("&($v),", &[("v", value.clone())]));
        pattern.extend(format!("__{i},").parse::<TokenStream>().expect("Rust"));
    }
    code("match ($on) { ($pattern) => { $body } }", &[("on", on), ("pattern", pattern), ("body", body)])
}

fn number(n: u64) -> TokenStream {
    TokenTree::Literal(Literal::u64_suffixed(n)).into()
}

fn list(values: &[(String, TokenStream)]) -> TokenStream {
    let list: String = values.iter().enumerate().map(|(i, (name, _))| format!("({name:?}, __{i} as &dyn ::std::fmt::Display),")).collect();
    list.parse().expect("Rust")
}

fn vars(values: &[(String, TokenStream)]) -> Vec<(String, String)> {
    values.iter().enumerate().map(|(i, (n, _))| (n.clone(), format!("__{i}"))).collect()
}

fn whole(core: TokenStream, input: TokenStream) -> Res<TokenStream> {
    let call = read(input)?;
    let [phrase] = &call.phrases[..] else { return Err(Bad("one phrase (tr_n! has one for one, and one for more)".into(), Span::call_site())) };
    let key = number(text::key(&call.context, &phrase.text));
    let english = TokenStream::from(TokenTree::Literal(phrase.literal.clone()));
    let values = values(&call, None)?;
    if values.is_empty() {
        return Ok(code("$core::lang::word($key, $english)", &[("core", core), ("key", key), ("english", english)]));
    }
    let body = code(
        "match $core::lang::now() {
            ::std::option::Option::None => $formatted,
            ::std::option::Option::Some(__l) => __l.fill($key, $english, &[$list]),
        }",
        &[("core", core), ("formatted", formatted(phrase, &vars(&values))), ("key", key), ("english", english), ("list", list(&values))],
    );
    Ok(bound(&values, body))
}

fn counted(core: TokenStream, input: TokenStream) -> Res<TokenStream> {
    let mut call = read(input)?;
    let Some((count, _, at)) = call.given.first().cloned() else { return Err(Bad("how many comes first: `n`, or `n = list.len()`".into(), Span::call_site())) };
    if call.phrases.len() == 1 {
        let p = &call.phrases[0];
        call.phrases.push(Phrase { text: p.text.clone(), literal: p.literal.clone() });
    }
    let [one, more] = &call.phrases[..] else { return Err(Bad("a phrase for one and a phrase for more".into(), Span::call_site())) };
    if !text::parts(&more.text).contains(&count.as_str()) {
        return Err(Bad(format!("the phrase for more doesn't say how many: it has no {{{count}}}"), at));
    }
    if let Some(p) = text::parts(&one.text).into_iter().find(|p| !text::parts(&more.text).contains(p)) {
        return Err(Bad(format!("only the phrase for one has {{{p}}}"), one.literal.span()));
    }
    let key = number(text::key(&call.context, &one.text));
    // How many comes first among the values.
    let values = values(&call, Some(&count))?;
    let v = vars(&values);
    let body = code(
        "let __n = $core::lang::Count::count(__0);
        match $core::lang::now() {
            ::std::option::Option::None => if __n == 1 { $one } else { $more },
            ::std::option::Option::Some(__l) => __l.fill_n($key, __n, $e1, $e2, &[$list]),
        }",
        &[
            ("core", core),
            ("one", formatted(one, &v)),
            ("more", formatted(more, &v)),
            ("key", key),
            ("e1", TokenTree::Literal(one.literal.clone()).into()),
            ("e2", TokenTree::Literal(more.literal.clone()).into()),
            ("list", list(&values)),
        ],
    );
    Ok(bound(&values, body))
}

fn constant(core: TokenStream, input: TokenStream) -> Res<TokenStream> {
    let call = read(input)?;
    let [phrase] = &call.phrases[..] else { return Err(Bad("one phrase".into(), Span::call_site())) };
    if !text::parts(&phrase.text).is_empty() || !call.given.is_empty() {
        return Err(Bad("a const has no parts: make it a fn, with tr!".into(), phrase.literal.span()));
    }
    Ok(code(
        "$core::lang::Word::new($key, $english)",
        &[("core", core), ("key", number(text::key(&call.context, &phrase.text))), ("english", TokenTree::Literal(phrase.literal.clone()).into())],
    ))
}

fn run(input: TokenStream, f: fn(TokenStream, TokenStream) -> Res<TokenStream>) -> TokenStream {
    let (core, rest) = core_and_rest(input);
    f(core, rest).unwrap_or_else(|Bad(why, span)| {
        let error: TokenStream = format!("::std::compile_error!({why:?})").parse().expect("Rust");
        error.into_iter().map(|mut t| (t.set_span(span), t).1).collect()
    })
}

/// `tr!`, by way of guild_core's.
#[proc_macro]
pub fn whole_phrase(input: TokenStream) -> TokenStream {
    run(input, whole)
}

/// `tr_n!`.
#[proc_macro]
pub fn counted_phrase(input: TokenStream) -> TokenStream {
    run(input, counted)
}

/// `word!`.
#[proc_macro]
pub fn const_phrase(input: TokenStream) -> TokenStream {
    run(input, constant)
}
