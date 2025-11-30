#![allow(unused_macros)]
#![allow(unused_variables)]
#![allow(dead_code)]
#![warn(clippy::all)]

use std::{
    cmp::Ordering,
    collections::HashMap,
    ops::{Add, Bound, Mul, Not, Range, RangeBounds, RangeFrom},
    slice,
    str::{self, Chars},
};

const NO_NAME_KEY: &str = "<NO-NAME>";

macro_rules! seq {
    ($e:expr) => {
      $e
    };
    ($e1:expr, $($e2:expr),+) => {
        Rule(SeqRule( $e1.0 , seq!( $( $e2 ),+ ).0 ))
    }
}

macro_rules! and {
    ($e:expr) => {
        $e
    };

    ($e1:expr, $($e2:expr),+) => {
        and($e1, and!( $( $e2 ),+ ) )
    }
}

macro_rules! or {
    ($e:expr) => {
        $e
    };
    ($e1:expr, $($e2:expr),+) => {
        or($e1, or!( $( $e2 ),+ ) )
    }
}

#[derive(Copy, Clone)]
struct Rule<T: Tokenizer>(T);

impl<T: Tokenizer> Rule<T> {
    fn check(&self, ctx: &mut Context) -> bool {
        self.0.check(ctx)
    }

    fn find<'callerscope>(&self, ctx: &mut Context<'callerscope>) -> Option<&'callerscope str> {
        let init = ctx.snapshot();
        if until(self.clone()).check(ctx) {
            let start = ctx.snapshot();
            if self.check(ctx) {
                let end = ctx.snapshot();
                return get_slice_between_slices(start.as_str(), end.as_str());
            }
        }
        ctx.restore(init);
        None
    }

    fn then<RULE>(self, other: Rule<RULE>) -> Rule<SeqRule<T, RULE>>
    where
        RULE: Tokenizer,
    {
        seq!(self, other)
    }

    fn maybe(self) -> Rule<RepeatRule<T, Range<usize>>> {
        optional(self)
    }

    fn not(self) -> Rule<NotRule<T>> {
        not(self)
    }

    fn or<RULE>(self, other: Rule<RULE>) -> Rule<OrRule<T, RULE>>
    where
        RULE: Tokenizer,
    {
        or!(self, other)
    }
}

fn get_slice_between_slices<'caller_scope>(
    str1: &'caller_scope str,
    str2: &'caller_scope str,
) -> Option<&'caller_scope str> {
    let s1 = str1.as_ptr();
    let s2 = str2.as_ptr();

    if s2 < s1 {
        return None;
    }

    let s1_end = unsafe { s1.add(str1.len()) };

    if !(s1..=s1_end).contains(&s2) {
        return None;
    }

    let result = unsafe {
        let span = s2.offset_from(s1).try_into().ok()?;
        slice::from_raw_parts(s1, span)
    };
    str::from_utf8(result).ok()
}

fn compare_snapshot<'callerscope>(
    first: &'callerscope str,
    second: &'callerscope str,
) -> Option<Ordering> {
    let s1 = first.as_ptr();
    let s2 = second.as_ptr();

    let (s1_end, s2_end) = unsafe { (s1.add(first.len()), s2.add(second.len())) };
    if !(s1..=s1_end).contains(&s2) && !(s2..=s2_end).contains(&s1) {
        return None;
    }

    Some(s1.cmp(&s2))
}

pub struct Context<'source> {
    state: Chars<'source>,
    matches: HashMap<&'static str, Vec<String>>,
}

impl<'inputstring> Context<'inputstring> {
    pub fn new(text: &'inputstring str) -> Self {
        Self {
            state: text.chars(),
            matches: HashMap::default(),
        }
    }

    fn next(&mut self) -> Option<char> {
        self.state.next()
    }

    fn previous(&mut self) -> Option<char> {
        self.state.next_back()
    }

    fn snapshot(&self) -> Chars<'inputstring> {
        self.state.clone()
    }

    fn restore(&mut self, pos: Chars<'inputstring>) {
        self.state = pos;
    }

    fn capture(&mut self, key: &'static str, start: &Chars<'inputstring>) {
        let string = get_slice_between_slices(start.as_str(), self.state.as_str())
            .expect("This is invalid invariant: cannot get the string between pointers")
            .to_string();
        self.matches.entry(key).or_default().push(string);
    }

    fn get_named(&self, key: &str) -> Option<&[String]> {
        self.matches.get(key).map(Vec::as_slice)
    }
}

pub trait Tokenizer: Clone
where
    Self: Sized,
{
    fn check(&self, ctx: &mut Context) -> bool;
}

#[derive(Copy, Clone)]
pub struct AnyRule;

impl Tokenizer for AnyRule {
    fn check(&self, ctx: &mut Context) -> bool {
        ctx.next().is_some()
    }
}

pub const ANY: Rule<AnyRule> = Rule(AnyRule);

#[derive(Clone)]

pub struct IsRule<'pattern>(&'pattern str);

impl Tokenizer for IsRule<'_> {
    fn check(&self, ctx: &mut Context) -> bool {
        let start = ctx.snapshot();
        for chpat in self.0.chars() {
            if let Some(chstr) = ctx.next() {
                if chstr == chpat {
                    continue;
                }
            }

            ctx.restore(start);
            return false;
        }
        true
    }
}

pub const fn exact(chr: &str) -> Rule<IsRule<'_>> {
    Rule(IsRule(chr))
}

#[derive(Clone)]
pub struct InRule<'pattern>(&'pattern str);

impl Tokenizer for InRule<'_> {
    fn check(&self, ctx: &mut Context) -> bool {
        let start = ctx.snapshot();
        if let Some(ch) = ctx.next() {
            if self.0.contains(ch) {
                return true;
            }
        }
        ctx.restore(start);
        false
    }
}

const fn within(set: &str) -> Rule<InRule<'_>> {
    Rule(InRule(set))
}

fn without(set: &str) -> Rule<RepeatRule<AndRule<AnyRule, NotRule<InRule<'_>>>, RangeFrom<usize>>> {
    until(within(set))
}

#[derive(Clone)]
pub struct SeqRule<LEFT, RIGHT>(LEFT, RIGHT);

impl<LEFT, RIGHT> Tokenizer for SeqRule<LEFT, RIGHT>
where
    LEFT: Tokenizer,
    RIGHT: Tokenizer,
{
    fn check(&self, ctx: &mut Context) -> bool {
        let start = ctx.snapshot();
        if self.0.check(ctx) && self.1.check(ctx) {
            true
        } else {
            ctx.restore(start);
            false
        }
    }
}

#[derive(Clone)]
pub struct EndRule;

impl Tokenizer for EndRule {
    fn check(&self, ctx: &mut Context) -> bool {
        let start = ctx.snapshot();
        if ctx.next().is_some() {
            ctx.restore(start);
            return false;
        }
        true
    }
}

const END: Rule<EndRule> = Rule(EndRule);

#[derive(Clone)]
pub struct BeginRule;

impl Tokenizer for BeginRule {
    fn check(&self, ctx: &mut Context) -> bool {
        let start = ctx.snapshot();
        if ctx.previous().is_some() {
            ctx.restore(start);
            return false;
        }
        true
    }
}

const BEGIN: Rule<BeginRule> = Rule(BeginRule);

#[derive(Clone)]
pub struct InRangeRule<CHARRANGE>(CHARRANGE);

impl<CHARRANGE> Tokenizer for InRangeRule<CHARRANGE>
where
    CHARRANGE: RangeBounds<char> + Clone,
{
    fn check(&self, ctx: &mut Context) -> bool {
        let start = ctx.snapshot();
        if let Some(ch) = ctx.next() {
            self.0.contains(&ch)
        } else {
            ctx.restore(start);
            false
        }
    }
}

const fn in_range<RANGE>(range: RANGE) -> Rule<InRangeRule<RANGE>>
where
    RANGE: RangeBounds<char> + Clone,
{
    Rule(InRangeRule(range))
}

#[derive(Clone)]
pub struct OrRule<LEFT, RIGHT>(LEFT, RIGHT);

impl<LEFT, RIGHT> Tokenizer for OrRule<LEFT, RIGHT>
where
    LEFT: Tokenizer,
    RIGHT: Tokenizer,
{
    fn check(&self, ctx: &mut Context) -> bool {
        let start = ctx.snapshot();
        if self.0.check(ctx) || self.1.check(ctx) {
            return true;
        }
        ctx.restore(start);
        false
    }
}

fn or<LEFT, RIGHT>(
    Rule { 0: left }: Rule<LEFT>,
    Rule { 0: right }: Rule<RIGHT>,
) -> Rule<OrRule<LEFT, RIGHT>>
where
    LEFT: Tokenizer,
    RIGHT: Tokenizer,
{
    Rule(OrRule(left, right))
}

#[derive(Clone)]
pub struct AndRule<LEFT, RIGHT>(LEFT, RIGHT);

impl<LEFT, RIGHT> Tokenizer for AndRule<LEFT, RIGHT>
where
    LEFT: Tokenizer,
    RIGHT: Tokenizer,
{
    fn check(&self, ctx: &mut Context) -> bool {
        let start = ctx.snapshot();
        if self.0.check(ctx) {
            let first = ctx.snapshot();
            ctx.restore(start);
            if self.1.check(ctx) {
                if let Some(Ordering::Greater) =
                    compare_snapshot(first.as_str(), ctx.snapshot().as_str())
                {
                    ctx.restore(first);
                }
                return true;
            }
        }
        false
    }
}

fn and<LEFT, RIGHT>(
    Rule { 0: left }: Rule<LEFT>,
    Rule { 0: right }: Rule<RIGHT>,
) -> Rule<AndRule<LEFT, RIGHT>>
where
    LEFT: Tokenizer,
    RIGHT: Tokenizer,
{
    Rule(AndRule(left, right))
}

#[derive(Clone)]
pub struct NotRule<RULE>(RULE);

impl<RULE> Tokenizer for NotRule<RULE>
where
    RULE: Tokenizer,
{
    fn check(&self, ctx: &mut Context) -> bool {
        let start = ctx.snapshot();
        if self.0.check(ctx) {
            ctx.restore(start);
            false
        } else {
            true
        }
    }
}

fn not<RULE>(Rule { 0: rule }: Rule<RULE>) -> Rule<NotRule<RULE>>
where
    RULE: Tokenizer,
{
    Rule(NotRule(rule))
}

const fn translate_bound(bounds: Bound<&usize>) -> usize {
    match bounds {
        Bound::Excluded(0) => 0,
        Bound::Excluded(x) => *x - 1,
        Bound::Unbounded => usize::MAX,
        Bound::Included(x) => *x,
    }
}
#[derive(Clone)]
pub struct RepeatRule<RULE, RANGE>(RULE, RANGE)
where
    RANGE: RangeBounds<usize> + Clone;

impl<RULE, TIMESRANGE> Tokenizer for RepeatRule<RULE, TIMESRANGE>
where
    RULE: Tokenizer,
    TIMESRANGE: RangeBounds<usize> + Clone,
{
    fn check(&self, ctx: &mut Context) -> bool {
        for i in 0usize..translate_bound(self.1.end_bound()) {
            if !self.0.check(ctx) {
                return self.1.contains(&i);
            }
        }
        true
    }
}

fn repeat<RULE, RANGE>(Rule { 0: rule }: Rule<RULE>, rng: RANGE) -> Rule<RepeatRule<RULE, RANGE>>
where
    RULE: Tokenizer,
    RANGE: RangeBounds<usize> + Clone,
{
    Rule(RepeatRule(rule, rng))
}

fn once<RULE>(rule: Rule<RULE>) -> Rule<RepeatRule<RULE, Range<usize>>>
where
    RULE: Tokenizer,
{
    repeat(rule, 1..2)
}

fn optional<RULE>(rule: Rule<RULE>) -> Rule<RepeatRule<RULE, Range<usize>>>
where
    RULE: Tokenizer,
{
    repeat(rule, 0..1)
}

fn one_or_more<RULE>(rule: Rule<RULE>) -> Rule<RepeatRule<RULE, RangeFrom<usize>>>
where
    RULE: Tokenizer,
{
    repeat(rule, 1..)
}

fn zero_or_more<RULE>(rule: Rule<RULE>) -> Rule<RepeatRule<RULE, RangeFrom<usize>>>
where
    RULE: Tokenizer,
{
    repeat(rule, 0..)
}

type ZeroOrMore<RULE> = Rule<RepeatRule<AndRule<AnyRule, NotRule<RULE>>, RangeFrom<usize>>>;

fn until<RULE>(rule: Rule<RULE>) -> ZeroOrMore<RULE>
where
    RULE: Tokenizer,
{
    zero_or_more(and!(ANY, not(rule)))
}

#[derive(Copy, Clone)]

pub struct CheckCharRule<VALIDATOR>(VALIDATOR);

impl<VALIDATOR> Tokenizer for CheckCharRule<VALIDATOR>
where
    VALIDATOR: Fn(char) -> bool + Copy,
{
    fn check(&self, ctx: &mut Context) -> bool {
        let start = ctx.snapshot();
        if let Some(ch) = ctx.next() {
            if self.0(ch) {
                return true;
            }
        }
        ctx.restore(start);
        false
    }
}

type CharFunction = fn(char) -> bool;

fn check_char<VALIDATOR>(function: VALIDATOR) -> Rule<CheckCharRule<VALIDATOR>>
where
    VALIDATOR: Fn(char) -> bool + Clone + Copy,
{
    Rule(CheckCharRule(function))
}

#[derive(Copy, Clone)]

pub struct CaptureRule<RULE>(&'static str, RULE);

impl<RULE> Tokenizer for CaptureRule<RULE>
where
    RULE: Tokenizer,
{
    fn check(&self, ctx: &mut Context) -> bool {
        let start = ctx.snapshot();
        if self.1.check(ctx) {
            ctx.capture(self.0, &start);
            return true;
        }
        ctx.restore(start);
        false
    }
}

fn named_capture<RULE>(str: &'static str, Rule { 0: rule }: Rule<RULE>) -> Rule<CaptureRule<RULE>>
where
    RULE: Tokenizer,
{
    Rule(CaptureRule(str, rule))
}

fn capture<RULE>(rule: Rule<RULE>) -> Rule<CaptureRule<RULE>>
where
    RULE: Tokenizer,
{
    named_capture(NO_NAME_KEY, rule)
}

#[derive(Clone)]
struct PeekRule<RULE>(RULE);

impl<RULE> Tokenizer for PeekRule<RULE>
where
    RULE: Tokenizer + Clone,
{
    fn check(&self, ctx: &mut Context) -> bool {
        let start = ctx.snapshot();
        if self.0.check(ctx) {
            ctx.restore(start);
            return true;
        }
        false
    }
}

fn peek<RULE>(Rule { 0: rule }: Rule<RULE>) -> Rule<PeekRule<RULE>>
where
    RULE: Tokenizer,
{
    Rule(PeekRule(rule))
}

type Symbol = Rule<
    NotRule<
        OrRule<
            OrRule<CheckCharRule<CharFunction>, CheckCharRule<CharFunction>>,
            CheckCharRule<CharFunction>,
        >,
    >,
>;

type Word = Rule<
    RepeatRule<
        OrRule<CheckCharRule<fn(char) -> bool>, CheckCharRule<fn(char) -> bool>>,
        RangeFrom<usize>,
    >,
>;

type Alphanumeric = Rule<
    OrRule<
        OrRule<CheckCharRule<CharFunction>, CheckCharRule<CharFunction>>,
        CheckCharRule<CharFunction>,
    >,
>;

const SMALL_ALPHABET: Rule<CheckCharRule<CharFunction>> = Rule(CheckCharRule(char::is_lowercase));
const CAPITAL_ALPHABET: Rule<CheckCharRule<CharFunction>> = Rule(CheckCharRule(char::is_uppercase));
const DIGIT: Rule<CheckCharRule<CharFunction>> = Rule(CheckCharRule(|c| char::is_digit(c, 10)));
const ALPHABET: Rule<OrRule<CheckCharRule<CharFunction>, CheckCharRule<CharFunction>>> =
    Rule(OrRule(SMALL_ALPHABET.0, CAPITAL_ALPHABET.0));
const ALPHANUMERIC: Alphanumeric = Rule(OrRule(ALPHABET.0, DIGIT.0));
const SYMBOL: Symbol = Rule(NotRule(ALPHANUMERIC.0));
const WHITESPACE: Rule<CheckCharRule<CharFunction>> = Rule(CheckCharRule(char::is_whitespace));
const WORD: Word = Rule(RepeatRule(ALPHABET.0, 1..));

fn check<RULE>(str: &str, rule: Rule<RULE>) -> bool
where
    RULE: Tokenizer,
{
    let mut ctx = Context::new(str);
    rule.check(&mut ctx)
}

pub struct FindIterator<'input, RULE>
where
    RULE: Tokenizer,
{
    ctx: Context<'input>,
    rule: Rule<RULE>,
}

impl<'inputstr, RULE> FindIterator<'inputstr, RULE>
where
    RULE: Tokenizer,
{
    fn new(str: &'inputstr str, rule: Rule<RULE>) -> Self {
        FindIterator {
            ctx: Context::new(str),
            rule,
        }
    }
}

impl<'inputstr, RULE> Iterator for FindIterator<'inputstr, RULE>
where
    RULE: Tokenizer,
{
    type Item = &'inputstr str;

    fn next(&mut self) -> Option<Self::Item> {
        self.rule.find(&mut self.ctx)
    }
}

fn find_iterator<RULE>(str: &str, rule: Rule<RULE>) -> FindIterator<'_, RULE>
where
    RULE: Tokenizer,
{
    FindIterator::new(str, rule)
}

fn replace<RULE>(str: &str, rule: Rule<RULE>, repl: &str) -> String
where
    RULE: Tokenizer,
{
    let mut ret = String::with_capacity(str.len());
    let mut ctx = Context::new(str);
    let mut start = ctx.snapshot();
    let finder = seq!(
        zero_or_more(and!(ANY, not(rule.clone()))),
        peek(rule.clone())
    );
    while finder.check(&mut ctx) {
        let slice = get_slice_between_slices(start.as_str(), ctx.snapshot().as_str())
            .expect("It will be so strange to crash here");
        ret.push_str(slice);
        ret.push_str(repl);
        rule.check(&mut ctx);
        start = ctx.snapshot();
    }
    ret.push_str(start.as_str());
    ret
}

pub struct ReplaceIterator<'input, 'replacement, RULE>
where
    RULE: Tokenizer,
{
    ctx: Context<'input>,
    last_state: Chars<'input>,
    rule: Rule<RULE>,
    replacement: &'replacement str,
    output: String,
}

struct Replacement<'input, 'buffer> {
    slice: &'input str,
    parent: &'buffer mut str,
}

impl<'inputstr, 'repl, RULE> ReplaceIterator<'inputstr, 'repl, RULE>
where
    RULE: Tokenizer,
{
    fn new(str: &'inputstr str, repl: &'repl str, rule: Rule<RULE>) -> Self {
        let ctx = Context::new(str);
        let last_state = ctx.snapshot();
        Self {
            ctx,
            last_state,
            rule,
            replacement: repl,
            output: String::with_capacity(str.len()),
        }
    }

    fn output(self) -> String {
        self.output
    }
}

impl<'inputstr, 'repl, RULE> Iterator for ReplaceIterator<'inputstr, 'repl, RULE>
where
    RULE: Tokenizer,
{
    type Item = ();

    fn next(&mut self) -> Option<Self::Item> {
        let finder = seq!(
            zero_or_more(and!(ANY, not(self.rule.clone()))),
            peek(self.rule.clone())
        );

        if !finder.check(&mut self.ctx) {
            self.output.push_str(self.last_state.as_str());
            return None;
        }

        let slice =
            get_slice_between_slices(self.last_state.as_str(), self.ctx.snapshot().as_str())
                .expect("It will be so strange to crash here");
        self.output += slice;
        self.output += self.replacement;
        self.rule.check(&mut self.ctx);
        self.last_state = self.ctx.snapshot();
        Some(())
    }
}

fn replace_iterator<'input, 'repl, RULE>(
    string: &'input str,
    repl: &'repl str,
    rule: Rule<RULE>,
) -> ReplaceIterator<'input, 'repl, RULE>
where
    RULE: Tokenizer,
{
    ReplaceIterator::new(string, repl, rule)
}

trait StrSliceExt<'string_lifetime> {
    fn find_iterator<RULE: Tokenizer>(
        self,
        rule: Rule<RULE>,
    ) -> FindIterator<'string_lifetime, RULE>;
    fn replace<RULE: Tokenizer>(self, rule: Rule<RULE>, repl: &str) -> String;
}

impl<'a> StrSliceExt<'a> for &'a str {
    fn find_iterator<RULE: Tokenizer>(self, rule: Rule<RULE>) -> FindIterator<'a, RULE> {
        find_iterator(self, rule)
    }

    fn replace<RULE: Tokenizer>(self, rule: Rule<RULE>, repl: &str) -> String {
        replace(self, rule, repl)
    }
}

impl<T, U> Add<Rule<U>> for Rule<T>
where
    T: Tokenizer,
    U: Tokenizer,
{
    type Output = Rule<SeqRule<T, U>>;

    fn add(self, rhs: Rule<U>) -> Self::Output {
        Rule(SeqRule(self.0, rhs.0))
    }
}

impl<T> Not for Rule<T>
where
    T: Tokenizer,
{
    type Output = Rule<NotRule<T>>;
    fn not(self) -> Self::Output {
        Rule(NotRule(self.0))
    }
}

impl<T, U> Mul<U> for Rule<T>
where
    T: Tokenizer,
    U: RangeBounds<usize> + Clone,
{
    type Output = Rule<RepeatRule<T, U>>;
    fn mul(self, rhs: U) -> Self::Output {
        repeat(self, rhs)
    }
}

#[cfg(test)]
mod tests {

    use super::*;

    #[test]
    fn test_context_next() {
        let l = "ooo";
        l.chars().next();
        let mut con = Context::new("Osama");
        assert_eq!(con.next(), Some('O'));
        assert_eq!(con.next(), Some('s'));
        assert_eq!(con.next(), Some('a'));
        assert_eq!(con.next(), Some('m'));
        assert_eq!(con.next(), Some('a'));
        assert_eq!(con.next(), None);
    }

    #[test]
    fn test_exact() {
        let mut con = Context::new("Osama");
        assert!(exact("O").check(&mut con));
        assert!(exact("s").check(&mut con));
        assert!(exact("a").check(&mut con));
        assert!(exact("m").check(&mut con));
        assert!(exact("a").check(&mut con));
        assert!(check("osama", exact("osama")))
    }

    #[test]
    fn test_seq() {
        let mut con = Context::new("Osama");
        assert!(!(exact("O") + exact("k")).check(&mut con));
        assert!((exact("O") + exact("s")).check(&mut con));
        let x = exact("a") + END;
        x.check(&mut con);
    }

    #[test]
    fn test_check() {
        assert!(check(
            "Osama",
            exact("O") + exact("s") + exact("a") + exact("m") + exact("a") + END
        ));
    }

    #[test]
    fn test_add() {
        assert!(check("Osama", seq!(exact("Os"), exact("ama"), END)));
    }

    #[test]
    fn test_in_range() {
        let k = exact("Osama") * (0..5);
        assert!(check("O", ALPHABET));
        assert!(!check("1", ALPHABET));
        assert!(!check("O", DIGIT));
        assert!(check("1", ALPHANUMERIC));
        assert!(check("A", ALPHANUMERIC));
        assert!(!check("!", ALPHANUMERIC));
    }

    #[test]
    fn test_within() {
        assert!(check("O", within("GONE")));
        assert!(!check("O", within("CAME")));
    }

    #[test]

    fn test_capture() {
        let mut ctx = Context::new("12345!!");
        let rule = zero_or_more(named_capture("abc", ALPHANUMERIC));
        rule.check(&mut ctx);
        assert_eq!(ctx.get_named("key"), None);
        assert!(ctx.get_named("abc").is_some());
        assert_eq!(ctx.get_named("abc").unwrap().len(), 5);
        assert_eq!(ctx.get_named("abc").unwrap()[0], "1");
        assert_eq!(ctx.get_named("abc").unwrap()[1], "2");
        assert_eq!(ctx.get_named("abc").unwrap()[2], "3");
        assert_eq!(ctx.get_named("abc").unwrap()[3], "4");
        assert_eq!(ctx.get_named("abc").unwrap()[4], "5");
        assert_eq!(ctx.get_named("abc").unwrap().get(5), None);
    }

    #[test]
    fn test_find() {
        let mut ctx = Context::new("xxxxxOsamaxxxxxCatxx");
        assert_eq!(exact("Osama").find(&mut ctx), Some("Osama"));
        assert_eq!(exact("Osama").find(&mut ctx), None);
        assert_eq!(exact("Cat").find(&mut ctx), Some("Cat"));
        assert_eq!(exact("Cat").find(&mut ctx), None);
    }

    #[test]
    fn test_find_iter() {
        let vec = "ABC...DEF.......GHI....JKL...XYZ"
            .find_iterator(one_or_more(ALPHABET))
            .collect::<Vec<_>>();

        assert_eq!(vec, vec!["ABC", "DEF", "GHI", "JKL", "XYZ"]);
    }

    #[test]
    fn test_replace() {
        let it = replace(
            "xxxxxOsamaOsamaxxDogxxxCatxxCatxx",
            or!(exact("Osama"), exact("Cat")),
            "AAA",
        );

        assert_eq!(it, "xxxxxAAAAAAxxDogxxxAAAxxAAAxx".to_owned());
        let it = replace(
            "xxxxxOsamaOsamaxxDogxxxCatxxCatxx",
            or!(exact("Osama"), exact("Cat")),
            "",
        );

        assert_eq!(it, "xxxxxxxDogxxxxxxx".to_owned());
    }

    #[test]
    fn test_until() {
        let mut ctx = Context::new("....ABC");

        assert!(seq!(until(exact("ABC")), exact("ABC")).check(&mut ctx));
    }

    #[test]
    fn test_replace_iter() {
        let mut it = replace_iterator(
            "xxxxxOsamaOsamaxxDogxxxCatxxCatxx",
            "AAA",
            or!(exact("Osama"), exact("Cat")),
        );

        it.next();
        assert_eq!(it.output, "xxxxxOsamaOsamaxxDogxxxCatxxCatxx".to_owned());
    }
}
