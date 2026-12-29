//! AETHERDEEP (LEDGER SR10595, the cloud's SR2051): no style sheet nests too deep. The parser bounds blocks and functions
//! at `MAX_NESTING`, `&` and `var()` keep to it, and what walks the document takes a tree of any depth. Everything runs on
//! a 512 KiB stack, half of what AETHER.ELF declares: an overflow ends the test process.

use css_core::cascade::{cascade, Conditions, Origin, RuleSet};
use css_core::matching::{dir_auto_first_strong, matches_list, Element, MatchContext};
use css_core::media::Environment;
use css_core::parser::{parse_component_values, MAX_NESTING};
use css_core::selectors::{parse_selector_str, Namespaces, HTML_NS};
use css_core::serialize::to_css;
use css_core::stylesheet::parse_stylesheet;
use css_core::values::{compute_custom_properties, parse_math, substitute_vars, LengthContext, MAX_SUBSTITUTED};
use css_core::CV;
use std::collections::BTreeMap;

const N: usize = 100_000;

fn small_stack(f: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new().stack_size(512 * 1024).spawn(f).unwrap().join().unwrap();
}

/// Element `at` of `n` `<p>`s, each in the last (`deep`) or each after the last.
#[derive(Clone, PartialEq, Debug)]
struct P {
    at: usize,
    n: usize,
    deep: bool,
}

impl P {
    fn to(&self, on_axis: bool, at: Option<usize>) -> Option<P> {
        at.filter(|&at| on_axis && at < self.n).map(|at| P { at, ..self.clone() })
    }
}

impl Element for P {
    fn local_name(&self) -> &str {
        "p"
    }
    fn namespace_url(&self) -> &str {
        HTML_NS
    }
    fn each_attr(&self, _: &mut dyn FnMut(&str, &str, &str) -> bool) -> bool {
        false
    }
    fn parent_element(&self) -> Option<P> {
        self.to(self.deep, self.at.checked_sub(1))
    }
    fn prev_sibling_element(&self) -> Option<P> {
        self.to(!self.deep, self.at.checked_sub(1))
    }
    fn next_sibling_element(&self) -> Option<P> {
        self.to(!self.deep, Some(self.at + 1))
    }
    fn first_child_element(&self) -> Option<P> {
        self.to(self.deep, Some(self.at + 1))
    }
    fn is_empty(&self) -> bool {
        true
    }
}

const ONE: P = P { at: 0, n: 1, deep: true };

/// The declarations `css` gives a lone `<p>`, as text.
fn styles(css: &str) -> Vec<String> {
    let sheet = parse_stylesheet(css);
    let env = Environment::viewport(1000.0, 700.0);
    let mut rules = RuleSet::new();
    rules.add_sheet(&sheet, Origin::Author, &Conditions { env: &env, supports: &|_| true, import: &|_| None });
    rules.build_index();
    let _ = rules.invalidation();
    cascade(&rules, &ONE, &[], None).iter().map(|a| format!("{}:{}", a.declaration.name, to_css(&a.declaration.value))).collect()
}

/// Each construct nested without end, closed and left open: nothing of it applies, and the rule after it does.
#[test]
fn endless_nesting_is_invalid_and_the_next_rule_stands() {
    small_stack(|| {
        for (open, mid, close, head, tail) in [
            ("@media all{", "p{color:red}", "}", "", ""),
            ("@supports (color:red){", "p{color:red}", "}", "", ""),
            ("@layer a{", "p{color:red}", "}", "", ""),
            ("@container (width>1px){", "p{color:red}", "}", "", ""),
            ("p{", "color:red", "}", "", ""),
            ("&{", "color:red", "}", "p{", "}"),
            (":not(", "b", ")", "p", "{color:red}"),
            (":is(:not(", "b", "))", "p", "{color:red}"),
            (":has(:is(", "b", "))", "p", "{color:red}"),
            ("(", "color:red", ")", "@supports ", "{p{color:red}}"),
            ("(not ", "(width)", ")", "@media ", "{p{color:red}}"),
            ("[", "a", "]", "p", "{color:red}"),
        ] {
            let css = format!("{head}{}{mid}{}{tail} p{{top:1px}}", open.repeat(N), close.repeat(N));
            assert_eq!(styles(&css).last().map(|s| s.as_str()), Some("top:1px"), "{open}");
            // `:is()` forgives: it drops what is invalid in it, matches nothing, and the `:not()` around that is true.
            assert_eq!(styles(&css).iter().any(|s| s == "color:red"), open == ":is(:not(", "{open}");
            let _ = styles(&format!("{head}{}{mid}", open.repeat(N)));
        }
    });
}

#[test]
fn nesting_below_the_bound_applies() {
    small_stack(|| {
        let media = |n: usize| styles(&format!("{}p{{color:red}}{}", "@media all{".repeat(n), "}".repeat(n)));
        assert_eq!(media(MAX_NESTING - 1), ["color:red"]);
        assert_eq!(media(MAX_NESTING), Vec::<String>::new());
        let not = |n: usize| styles(&format!("p{}b{}{{color:red}}", ":not(".repeat(n), ")".repeat(n)));
        assert_eq!(not(MAX_NESTING - 1), ["color:red"]);
        assert_eq!(not(MAX_NESTING + 1), Vec::<String>::new());
        assert_eq!(styles(&format!("{}color:red{}", "p,b{&{".repeat(5), "}}".repeat(5))), Vec::<String>::new());
        assert_eq!(styles(&format!("p{{{}color:red{}}}", "&{".repeat(20), "}".repeat(20))), ["color:red"]);
    });
}

#[test]
fn endless_calc_is_invalid() {
    small_stack(|| {
        let cx = LengthContext { font_size: 16.0, root_font_size: 16.0, viewport_width: 1000.0, viewport_height: 700.0, percent_basis: None };
        let math = |f: &str, n: usize| parse_math(&parse_component_values(&format!("{}1px{}", f.repeat(n), ")".repeat(n)))[0]).and_then(|c| c.resolve(&cx)?.px());
        for f in ["calc(", "min(", "abs(", "calc(1px*0 + "] {
            assert_eq!(math(f, MAX_NESTING), Some(1.0), "{f}");
            assert_eq!(math(f, MAX_NESTING + 1), None, "{f}");
            assert_eq!(math(f, N), None, "{f}");
        }
        assert_eq!(styles(&format!("p{{width:calc{};top:1px}}", "(".repeat(N))).len(), 1);
    });
}

/// `&` copies the parent's list, so each level would double it: 40 levels were 2^40 selectors.
#[test]
fn doubling_nested_selectors_stops() {
    small_stack(|| {
        for unit in ["&&{", "& &{", "&,&{", ":is(&,&){"] {
            let css = format!("p{{{}color:red{}}} p{{top:1px}}", unit.repeat(40), "}".repeat(40));
            assert_eq!(styles(&css), ["top:1px"], "{unit}");
        }
        // As the page's author would write it, it applies.
        assert_eq!(styles("p,b,i{&,&:not(b){&&{color:red}}}"), ["color:red"]);
    });
}

#[test]
fn var_chains_of_any_length_resolve_and_growth_stops() {
    small_stack(|| {
        let v = |s: &str| parse_component_values(s);
        let chain = |unit: &dyn Fn(usize) -> String, n: usize| {
            let mut all: Vec<(String, Vec<CV>)> = (0..n).map(|i| (format!("--a{i}"), v(&unit(i + 1)))).collect();
            all.push((format!("--a{n}"), v("red")));
            compute_custom_properties(&all, &BTreeMap::new())
        };
        let long = chain(&|i| format!("var(--a{i})"), 20_000);
        assert_eq!(long.get("--a0").map(|v| to_css(v)).as_deref(), Some("red"));
        let double = chain(&|i| format!("var(--a{i}) var(--a{i})"), 60);
        assert!(double.values().all(|v| v.len() <= MAX_SUBSTITUTED));
        assert!(!double.contains_key("--a0") && double.contains_key("--a55"));
        let nested = chain(&|i| format!("f(var(--a{i}))"), 1000);
        assert!(!nested.contains_key("--a0"));
        assert!(nested.contains_key(&format!("--a{}", 1000 - MAX_NESTING)));
        assert!(!nested.contains_key(&format!("--a{}", 1000 - MAX_NESTING - 1)));
        // A cycle drops every property in it and nothing else.
        let got = compute_custom_properties(
            &[("--x".into(), v("var(--y)")), ("--y".into(), v("var(--z)")), ("--z".into(), v("var(--y)")), ("--w".into(), v("var(--x, 1)"))],
            &BTreeMap::new(),
        );
        assert_eq!(got.keys().map(|k| k.as_str()).collect::<Vec<_>>(), ["--w"]);
        assert_eq!(substitute_vars(&v("a f(var(--q, b)) c"), &|_| None).map(|v| to_css(&v)), Ok("a f(b) c".into()));
    });
}

/// A selector of many compounds, on a tree of any depth (script builds one without the parser).
#[test]
fn long_selectors_match_without_recursion() {
    small_stack(|| {
        let ns = Namespaces::default();
        let hit = |s: &str, p: &P| matches_list(&parse_selector_str(s, &ns).unwrap(), p, &MatchContext::new());
        for (comb, deep) in [(">", true), (" ", true), ("+", false), ("~", false)] {
            let p = P { at: N - 1, n: N, deep };
            assert!(hit(&format!("{}p", format!("p{comb}").repeat(N - 1)), &p), "{comb}");
            assert!(!hit(&format!("b{comb}{}p", format!("p{comb}").repeat(50)), &P { at: 60, n: 61, deep }), "{comb}");
        }
        // Backtracking: the nearest candidate fails to the left, a farther one does not.
        let p = P { at: 5, n: 6, deep: true };
        assert!(hit("p:root > p p", &p));
        assert!(hit("p:root > p > p p > p", &p));
        assert!(!hit("p:root > p > p > p > p > p > p", &p));
        assert!(!hit("p:root > p:root p", &p));
    });
}

#[test]
fn dir_auto_searches_a_tree_of_any_depth() {
    small_stack(|| {
        // Every element holds the next, then a text: the innermost text is first in tree order only at the bottom.
        let kids = |e: &P, visit: &mut dyn FnMut(Option<&str>, Option<&P>) -> bool| -> bool {
            e.first_child_element().is_some_and(|c| visit(None, Some(&c))) || visit(Some(if e.at + 1 == e.n { "R" } else { "L" }), None)
        };
        let strong = |c: char| match c {
            'R' => Some(true),
            'L' => Some(false),
            _ => None,
        };
        assert_eq!(dir_auto_first_strong(&P { at: 0, n: N, deep: true }, &kids, strong), Some(true));
    });
}

/// A small random tree: node `i`'s parent is `up[i]` (an earlier node; 0 is the root), its name `name[i]`.
#[derive(Clone)]
struct T<'a> {
    at: usize,
    up: &'a [usize],
    name: &'a [&'static str],
}

impl PartialEq for T<'_> {
    fn eq(&self, o: &Self) -> bool {
        self.at == o.at
    }
}

impl T<'_> {
    fn go(&self, at: Option<usize>) -> Option<Self> {
        at.map(|at| T { at, ..self.clone() })
    }
    fn sib(&self, i: usize) -> bool {
        i > 0 && self.at > 0 && self.up[i] == self.up[self.at]
    }
}

impl Element for T<'_> {
    fn local_name(&self) -> &str {
        self.name[self.at]
    }
    fn namespace_url(&self) -> &str {
        HTML_NS
    }
    fn each_attr(&self, _: &mut dyn FnMut(&str, &str, &str) -> bool) -> bool {
        false
    }
    fn parent_element(&self) -> Option<Self> {
        self.go((self.at > 0).then(|| self.up[self.at]))
    }
    fn prev_sibling_element(&self) -> Option<Self> {
        self.go((1..self.at).rev().find(|&i| self.sib(i)))
    }
    fn next_sibling_element(&self) -> Option<Self> {
        self.go((self.at + 1..self.up.len()).find(|&i| self.sib(i)))
    }
    fn first_child_element(&self) -> Option<Self> {
        self.go((1..self.up.len()).find(|&i| self.up[i] == self.at))
    }
    fn is_empty(&self) -> bool {
        self.first_child_element().is_none()
    }
}

/// Every way to place the compounds, the plain recursive way.
fn naive(names: &[&str], combs: &[char], e: &T) -> bool {
    let (Some(last), rest) = (names.last(), &names[..names.len() - 1]) else { return true };
    if e.local_name() != *last {
        return false;
    }
    let Some((comb, combs)) = combs.split_last() else { return true };
    fn step<'a>(e: &T<'a>, comb: char) -> Option<T<'a>> {
        if matches!(comb, '>' | ' ') { e.parent_element() } else { e.prev_sibling_element() }
    }
    let mut at = step(e, *comb);
    while let Some(x) = at {
        if naive(rest, combs, &x) {
            return true;
        }
        at = step(&x, *comb).filter(|_| matches!(comb, ' ' | '~'));
    }
    false
}

#[test]
fn matching_agrees_with_every_placement_tried() {
    let mut s = 0x9E37_79B9_7F4A_7C15u64;
    let mut next = |n: usize| {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        (s >> 33) as usize % n
    };
    let (ns, mut hits, mut misses) = (Namespaces::default(), 0, 0);
    for _ in 0..4000 {
        let n = 2 + next(12);
        let up: Vec<usize> = (0..n).map(|i| if i == 0 { 0 } else { i - 1 - next(i.min(3)) }).collect();
        let name: Vec<&'static str> = (0..n).map(|_| ["a", "b"][next(2)]).collect();
        let k = 1 + next(6);
        let names: Vec<&str> = (0..k).map(|_| ["a", "b"][next(2)]).collect();
        let combs: Vec<char> = (1..k).map(|_| [' ', '>', '+', '~'][next(4)]).collect();
        let sel: String = names.iter().enumerate().map(|(i, n)| if i == 0 { n.to_string() } else { format!("{}{n}", combs[i - 1]) }).collect();
        let list = parse_selector_str(&sel, &ns).unwrap();
        for at in 0..n {
            let e = T { at, up: &up, name: &name };
            let want = naive(&names, &combs, &e);
            assert_eq!(matches_list(&list, &e, &MatchContext::new()), want, "{sel} at {at} of {up:?} {name:?}");
            *(if want { &mut hits } else { &mut misses }) += 1;
        }
    }
    assert!(hits > 500 && misses > 500, "{hits} {misses}");
}

/// Every copy counts, not only each rule's or each value's own: a kilobyte of CSS made hundreds of megabytes of them.
#[test]
fn a_small_sheet_makes_no_large_one() {
    small_stack(|| {
        // Thousands of simple selectors, copied by each rule nested in them.
        for inner in ["&{color:red}", "@media all{color:red}", "b{color:red}", "color:red;b{top:1px}"] {
            let css = format!("a{{{}{}{}}} p{{top:1px}}", "&&{".repeat(12), inner.repeat(200), "}".repeat(12));
            assert!(css.len() < 5000);
            let sheet = format!("{:?}", parse_stylesheet(&css));
            let copies = sheet.matches("Type {").count();
            assert!(copies <= 2 * css_core::selectors::MAX_SHEET_COPIES, "{inner}: {copies}");
            assert!(styles(&css).contains(&"top:1px".to_string()), "{inner}: the other rules stand");
        }
        // A long name is not one selector.
        let css = format!("{}{{{}}}", format!(".{}", "n".repeat(100_000)), "&{color:red}".repeat(5000));
        let kept: usize = parse_stylesheet(&css).rules.iter().map(|r| format!("{r:?}").len()).sum();
        assert!(kept < 32 << 20, "{kept}");
        // An ordinary sheet of nested rules is whole: 10,000 of them.
        let sheet = parse_stylesheet(&format!(".card,.panel{{{}}}", ".title{color:red}".repeat(10_000)));
        let [css_core::stylesheet::CssRule::Style(card)] = &sheet.rules[..] else { panic!("one rule") };
        assert_eq!(card.children.len(), 10_000);

        let v = |s: &str| parse_component_values(s);
        let mut all: Vec<(String, Vec<CV>)> = vec![("--a0".into(), v("x x"))];
        all.extend((1..40).map(|i| (format!("--a{i}"), v(&format!("var(--a{0}) var(--a{0})", i - 1)))));
        all.extend((0..500).map(|i| (format!("--b{i}"), v("var(--a14)"))));
        all.push(("--c".into(), v("plain")));
        all.push(("--s".into(), v(&format!("\"{}\"", "s".repeat(100_000)))));
        all.extend((0..500).map(|i| (format!("--t{i}"), v("var(--s)"))));
        let got = compute_custom_properties(&all, &BTreeMap::new());
        let total: usize = got.values().map(|v| css_core::values::weight_of(v)).sum();
        assert!(total <= 2 * MAX_SUBSTITUTED, "{total}");
        assert!(got.contains_key("--c") && got.contains_key("--a10"));

        // Each refers to the next and back to the first: one cycle, found once.
        let n = 5_000;
        let all: Vec<(String, Vec<CV>)> = (0..n).map(|i| (format!("--p{i}"), v(&format!("var(--p{}) var(--p0)", i + 1)))).chain([(format!("--p{n}"), v("red"))]).collect();
        let got = compute_custom_properties(&all, &BTreeMap::new());
        assert_eq!(got.into_keys().collect::<Vec<_>>(), [format!("--p{n}")]);
    });
}
