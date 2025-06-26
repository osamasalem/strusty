//#![allow(clippy::type_complexity)]
#![allow(unused_macros)]

use std::{
    cmp::Ordering,
    ops::{Bound, Range, RangeBounds, RangeFrom},
    slice,
    str::{self, Chars},
};

pub trait ContextLike<'input> {
    const HAS_CAPTURE_CALLBACK: bool;
    fn next(&mut self) -> Option<char>;
    fn previous(&mut self) -> Option<char>;
    fn snapshot(&self) -> Chars<'input>;
    fn restore(&mut self, pos: Chars<'input>);
    fn call_capture_callback(&mut self, key: &'static str, start: Chars<'input>);
}

fn get_slice_between_slices<'caller_scope>(
    str1: &'caller_scope str,
    str2: &'caller_scope str,
) -> Option<&'caller_scope str> {
    let s1 = str1.as_ptr();
    let s2 = str2.as_ptr();

    unsafe {
        let s1_end = s1.add(str1.len());

        if !(s1..=s1_end).contains(&s2) {
            return None;
        }

        let span = s2.offset_from(s1).try_into().ok()?;
        let result = slice::from_raw_parts(s1, span);
        str::from_utf8(result).ok()
    }
}

pub struct DefaultContext<'source> {
    iter: Chars<'source>,
}

impl<'source> DefaultContext<'source> {
    pub fn new(text: &'source str) -> Self {
        Self { iter: text.chars() }
    }
}

impl<'inputstring> ContextLike<'inputstring> for DefaultContext<'inputstring> {
    const HAS_CAPTURE_CALLBACK: bool = false;

    fn next(&mut self) -> Option<char> {
        self.iter.next()
    }

    fn previous(&mut self) -> Option<char> {
        self.iter.next_back()
    }

    fn snapshot(&self) -> Chars<'inputstring> {
        self.iter.clone()
    }

    fn restore(&mut self, pos: Chars<'inputstring>) {
        self.iter = pos;
    }

    fn call_capture_callback(&mut self, _: &'static str, _: Chars<'inputstring>) {
        unreachable!()
    }
}

#[inline]
fn default_context(text: &str) -> impl ContextLike<'_> + '_ {
    DefaultContext::new(text)
}

fn compare_snapshot(this: &Chars, str1: &Chars) -> Option<Ordering> {
    let str1 = str1.as_str();
    let str2 = this.as_str();
    let s1 = str1.as_ptr();
    let s2 = str2.as_ptr();

    unsafe {
        let s1_end = s1.add(str1.len());
        let s2_end = s2.add(str2.len());

        if !(s1..=s1_end).contains(&s2) && !(s2..=s2_end).contains(&s1) {
            return None;
        }

        Some(s1.cmp(&s2))
    }
}

pub struct MatchContext<'source, CALLBACK>
where
    CALLBACK: FnMut(&'static str, &'source str),
{
    inner_ctx: DefaultContext<'source>,
    capture_callback: CALLBACK,
}

impl<'source, CALLBACK> MatchContext<'source, CALLBACK>
where
    CALLBACK: FnMut(&'static str, &'source str),
{
    pub fn new(text: &'source str, cb: CALLBACK) -> Self {
        Self {
            inner_ctx: DefaultContext::new(text),
            capture_callback: cb,
        }
    }
}

impl<'inputstring, CALLBACK> ContextLike<'inputstring> for MatchContext<'inputstring, CALLBACK>
where
    CALLBACK: FnMut(&'static str, &'inputstring str),
{
    const HAS_CAPTURE_CALLBACK: bool = true;

    fn next(&mut self) -> Option<char> {
        self.inner_ctx.next()
    }

    fn previous(&mut self) -> Option<char> {
        self.inner_ctx.previous()
    }

    fn snapshot(&self) -> Chars<'inputstring> {
        self.inner_ctx.snapshot()
    }

    fn restore(&mut self, pos: Chars<'inputstring>) {
        self.inner_ctx.restore(pos);
    }

    fn call_capture_callback(&mut self, key: &'static str, start: Chars<'inputstring>) {
        let point = self.snapshot();
        let slice = get_slice_between_slices(start.as_str(), point.as_str());
        if let Some(slice) = slice {
            (self.capture_callback)(key, slice);
        }
    }
}

macro_rules! seq {
    ($e:expr) => {
      $e
    };
    ($e1:expr, $($e2:expr),+) => {
        seq( $e1 , seq!( $( $e2 ),+ ) )
    }
}

pub trait Tokenizer: Clone
where
    Self: Sized,
{
    fn check<'callerscope, CONTEXT>(&self, ctx: &mut CONTEXT) -> bool
    where
        CONTEXT: ContextLike<'callerscope>;

    fn find<'callerscope>(
        &self,
        ctx: &mut impl ContextLike<'callerscope>,
    ) -> Option<&'callerscope str> {
        let init = ctx.snapshot();
        if zero_or_more(and(ANY, not(self.clone()))).check(ctx) {
            let start = ctx.snapshot();
            if self.check(ctx) {
                let end = ctx.snapshot();
                return get_slice_between_slices(start.as_str(), end.as_str());
            }
        }
        ctx.restore(init);
        None
    }

    fn then<RULE>(self, other: RULE) -> SeqRule<Self, RULE>
    where
        RULE: Tokenizer,
    {
        seq(self, other)
    }

    fn maybe(self) -> RepeatRule<Self, Range<usize>> {
        optional(self)
    }

    fn negated(self) -> NotRule<Self> {
        not(self)
    }

    fn or<RULE>(self, other: RULE) -> OrRule<Self, RULE>
    where
        RULE: Tokenizer,
    {
        or(self, other)
    }
}

#[derive(Copy, Clone)]
pub struct AnyRule;

impl Tokenizer for AnyRule {
    fn check<'callerscope, CONTEXT>(&self, ctx: &mut CONTEXT) -> bool
    where
        CONTEXT: ContextLike<'callerscope>,
    {
        ctx.next().is_some()
    }
}

pub const ANY: AnyRule = AnyRule;

#[derive(Clone)]

pub struct IsRule<'pattern>(&'pattern str);

impl Tokenizer for IsRule<'_> {
    fn check<'callerscope, CONTEXT>(&self, ctx: &mut CONTEXT) -> bool
    where
        CONTEXT: ContextLike<'callerscope>,
    {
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

pub const fn exact(chr: &str) -> IsRule<'_> {
    IsRule(chr)
}

#[derive(Clone)]
pub struct InRule<'pattern>(&'pattern str);

impl Tokenizer for InRule<'_> {
    fn check<'callerscope, CONTEXT>(&self, ctx: &mut CONTEXT) -> bool
    where
        CONTEXT: ContextLike<'callerscope>,
    {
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

pub const fn within(set: &str) -> InRule<'_> {
    InRule(set)
}

#[derive(Clone)]
pub struct SeqRule<LEFT, RIGHT>(LEFT, RIGHT);

impl<LEFT, RIGHT> Tokenizer for SeqRule<LEFT, RIGHT>
where
    LEFT: Tokenizer,
    RIGHT: Tokenizer,
{
    fn check<'callerscope, CONTEXT>(&self, ctx: &mut CONTEXT) -> bool
    where
        CONTEXT: ContextLike<'callerscope>,
    {
        let start = ctx.snapshot();
        if self.0.check(ctx) && self.1.check(ctx) {
            true
        } else {
            ctx.restore(start);
            false
        }
    }
}

const fn seq<LEFT, RIGHT>(left: LEFT, right: RIGHT) -> SeqRule<LEFT, RIGHT>
where
    LEFT: Tokenizer,
    RIGHT: Tokenizer,
{
    SeqRule(left, right)
}

#[derive(Clone)]
pub struct EndRule;

impl Tokenizer for EndRule {
    fn check<'callerscope, CONTEXT>(&self, ctx: &mut CONTEXT) -> bool
    where
        CONTEXT: ContextLike<'callerscope>,
    {
        let start = ctx.snapshot();
        if ctx.next().is_some() {
            ctx.restore(start);
            return false;
        }
        true
    }
}

pub const END: EndRule = EndRule;

#[derive(Clone)]
pub struct BeginRule;

impl Tokenizer for BeginRule {
    fn check<'callerscope, CONTEXT>(&self, ctx: &mut CONTEXT) -> bool
    where
        CONTEXT: ContextLike<'callerscope>,
    {
        let start = ctx.snapshot();
        if ctx.previous().is_some() {
            ctx.restore(start);
            return false;
        }
        true
    }
}

pub const BEGIN: BeginRule = BeginRule;

#[derive(Clone)]
pub struct InRangeRule<CHARRANGE>(CHARRANGE);

impl<CHARRANGE> Tokenizer for InRangeRule<CHARRANGE>
where
    CHARRANGE: RangeBounds<char> + Clone,
{
    fn check<'callerscope, CONTEXT>(&self, ctx: &mut CONTEXT) -> bool
    where
        CONTEXT: ContextLike<'callerscope>,
    {
        let start = ctx.snapshot();
        if let Some(ch) = ctx.next() {
            self.0.contains(&ch)
        } else {
            ctx.restore(start);
            false
        }
    }
}

pub const fn in_range<RANGE>(range: RANGE) -> InRangeRule<RANGE>
where
    RANGE: RangeBounds<char>,
{
    InRangeRule(range)
}

#[derive(Clone)]
pub struct OrRule<LEFT, RIGHT>(LEFT, RIGHT);

impl<LEFT, RIGHT> Tokenizer for OrRule<LEFT, RIGHT>
where
    LEFT: Tokenizer,
    RIGHT: Tokenizer,
{
    fn check<'callerscope, CONTEXT>(&self, ctx: &mut CONTEXT) -> bool
    where
        CONTEXT: ContextLike<'callerscope>,
    {
        let start = ctx.snapshot();
        if self.0.check(ctx) || self.1.check(ctx) {
            return true;
        }
        ctx.restore(start);
        false
    }
}

pub const fn or<LEFT, RIGHT>(left: LEFT, right: RIGHT) -> OrRule<LEFT, RIGHT>
where
    LEFT: Tokenizer,
    RIGHT: Tokenizer,
{
    OrRule(left, right)
}

macro_rules! or {
    ($e:expr) => {
        $e
    };
    ($e1:expr, $($e2:expr),+) => {
        or($e1, or!( $( $e2 ),+ ) )
    }
}

#[derive(Clone)]
struct AndRule<LEFT, RIGHT>(LEFT, RIGHT);

impl<LEFT, RIGHT> Tokenizer for AndRule<LEFT, RIGHT>
where
    LEFT: Tokenizer,
    RIGHT: Tokenizer,
{
    fn check<'callerscope, CONTEXT>(&self, ctx: &mut CONTEXT) -> bool
    where
        CONTEXT: ContextLike<'callerscope>,
    {
        let start = ctx.snapshot();
        if self.0.check(ctx) {
            let first = ctx.snapshot();
            ctx.restore(start);
            if self.1.check(ctx) {
                if let Some(Ordering::Greater) = compare_snapshot(&ctx.snapshot(), &first) {
                    ctx.restore(first);
                }
                return true;
            }
        }
        false
    }
}

const fn and<LEFT, RIGHT>(left: LEFT, right: RIGHT) -> AndRule<LEFT, RIGHT>
where
    LEFT: Tokenizer,
    RIGHT: Tokenizer,
{
    AndRule(left, right)
}

macro_rules! and {
    ($e:expr) => {
        $e
    };

    ($e1:expr, $($e2:expr),+) => {
        and($e1, and!( $( $e2 ),+ ) )
    }
}

#[derive(Clone)]
pub struct NotRule<RULE>(RULE);

impl<RULE> Tokenizer for NotRule<RULE>
where
    RULE: Tokenizer,
{
    fn check<'callerscope, CONTEXT>(&self, ctx: &mut CONTEXT) -> bool
    where
        CONTEXT: ContextLike<'callerscope>,
    {
        let start = ctx.snapshot();
        if self.0.check(ctx) {
            ctx.restore(start);
            false
        } else {
            true
        }
    }
}

const fn not<RULE>(rule: RULE) -> NotRule<RULE>
where
    RULE: Tokenizer,
{
    NotRule(rule)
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
    fn check<'callerscope, CONTEXT>(&self, ctx: &mut CONTEXT) -> bool
    where
        CONTEXT: ContextLike<'callerscope>,
    {
        for i in 0usize..translate_bound(self.1.end_bound()) {
            if !self.0.check(ctx) {
                return self.1.contains(&i);
            }
        }
        true
    }
}

pub const fn repeat<RULE, RANGE>(rule: RULE, rng: RANGE) -> RepeatRule<RULE, RANGE>
where
    RULE: Tokenizer,
    RANGE: RangeBounds<usize> + Clone,
{
    RepeatRule(rule, rng)
}

pub const fn once<RULE>(rule: RULE) -> RepeatRule<RULE, Range<usize>>
where
    RULE: Tokenizer,
{
    repeat(rule, 1..2)
}

pub const fn optional<RULE>(rule: RULE) -> RepeatRule<RULE, Range<usize>>
where
    RULE: Tokenizer,
{
    repeat(rule, 0..1)
}

pub const fn one_or_more<RULE>(rule: RULE) -> RepeatRule<RULE, RangeFrom<usize>>
where
    RULE: Tokenizer,
{
    repeat(rule, 1..)
}

pub const fn zero_or_more<RULE>(rule: RULE) -> RepeatRule<RULE, RangeFrom<usize>>
where
    RULE: Tokenizer,
{
    repeat(rule, 0..)
}

#[derive(Copy, Clone)]

pub struct CheckCharRule<VALIDATOR>(VALIDATOR);

impl<VALIDATOR> Tokenizer for CheckCharRule<VALIDATOR>
where
    VALIDATOR: Fn(char) -> bool + Copy,
{
    fn check<'callerscope, CONTEXT>(&self, ctx: &mut CONTEXT) -> bool
    where
        CONTEXT: ContextLike<'callerscope>,
    {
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

pub const fn check_char<VALIDATOR>(function: VALIDATOR) -> CheckCharRule<VALIDATOR>
where
    VALIDATOR: Fn(char) -> bool,
{
    CheckCharRule(function)
}

#[derive(Copy, Clone)]

pub struct CaptureRule<RULE>(&'static str, RULE);

impl<RULE> Tokenizer for CaptureRule<RULE>
where
    RULE: Tokenizer,
{
    fn check<'callerscope, CONTEXT>(&self, ctx: &mut CONTEXT) -> bool
    where
        CONTEXT: ContextLike<'callerscope>,
    {
        let start = ctx.snapshot();
        if self.1.check(ctx) {
            if CONTEXT::HAS_CAPTURE_CALLBACK {
                ctx.call_capture_callback(self.0, start);
            }
            return true;
        }
        ctx.restore(start);
        false
    }
}

pub const fn capture<RULE>(str: &'static str, rule: RULE) -> CaptureRule<RULE>
where
    RULE: Tokenizer,
{
    CaptureRule(str, rule)
}

type Symbol = NotRule<
    OrRule<
        OrRule<CheckCharRule<CharFunction>, CheckCharRule<CharFunction>>,
        CheckCharRule<CharFunction>,
    >,
>;
type Word = RepeatRule<
    OrRule<CheckCharRule<fn(char) -> bool>, CheckCharRule<fn(char) -> bool>>,
    RangeFrom<usize>,
>;
type Alphanumeric = OrRule<
    OrRule<CheckCharRule<CharFunction>, CheckCharRule<CharFunction>>,
    CheckCharRule<CharFunction>,
>;

pub const SMALL_ALPHABET: CheckCharRule<CharFunction> = check_char(char::is_lowercase);
pub const CAPITAL_ALPHABET: CheckCharRule<CharFunction> = check_char(char::is_uppercase);
pub const DIGIT: CheckCharRule<CharFunction> = check_char(|c| char::is_digit(c, 10));
pub const ALPHABET: OrRule<CheckCharRule<CharFunction>, CheckCharRule<CharFunction>> =
    or(SMALL_ALPHABET, CAPITAL_ALPHABET);
pub const ALPHANUMERIC: Alphanumeric = or(ALPHABET, DIGIT);
pub const SYMBOL: Symbol = not(ALPHANUMERIC);
pub const WHITESPACE: CheckCharRule<CharFunction> = check_char(char::is_whitespace);
pub const WORD: Word = one_or_more(ALPHABET);

pub fn check<RULE>(str: &str, rule: RULE) -> bool
where
    RULE: Tokenizer,
{
    let mut ctx = default_context(str);
    rule.check(&mut ctx)
}

pub fn match_callback<'inputstr, RULE, CALLBACK>(
    inputstr: &'inputstr str,
    rule: RULE,
    callback: CALLBACK,
) -> bool
where
    RULE: Tokenizer,
    CALLBACK: FnMut(&'static str, &'inputstr str),
{
    let mut ctx = MatchContext::new(inputstr, callback);
    rule.check(&mut ctx)
}

pub struct FindIterator<'input, RULE> {
    ctx: DefaultContext<'input>,
    rule: RULE,
}

impl<'inputstr, RULE> FindIterator<'inputstr, RULE>
where
    RULE: Tokenizer,
{
    fn new(str: &'inputstr str, rule: RULE) -> Self {
        FindIterator {
            ctx: DefaultContext::new(str),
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

pub fn find<RULE>(str: &str, rule: RULE) -> FindIterator<'_, RULE>
where
    RULE: Tokenizer,
{
    FindIterator::new(str, rule)
}

pub fn replace<RULE>(str: &str, rule: RULE, repl: &str) -> String
where
    RULE: Tokenizer,
{
    let mut ret = String::with_capacity(str.len());
    let mut ctx = default_context(str);
    let mut start = str;
    while let Some(s) = rule.find(&mut ctx) {
        let slice =
            get_slice_between_slices(start, s).expect("It will be so strange to crash here");
        ret.push_str(slice);
        ret.push_str(repl);
        start = ctx.snapshot().as_str();
    }
    ret.push_str(start);
    ret
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    #[test]
    fn test_context_next() {
        let l = "ooo";
        l.chars().next();
        let mut con = default_context("Osama");
        assert_eq!(con.next(), Some('O'));
        assert_eq!(con.next(), Some('s'));
        assert_eq!(con.next(), Some('a'));
        assert_eq!(con.next(), Some('m'));
        assert_eq!(con.next(), Some('a'));
        assert_eq!(con.next(), None);
    }

    #[test]
    fn test_exact() {
        let mut con = default_context("Osama");
        assert!(exact("O").check(&mut con));
        assert!(exact("s").check(&mut con));
        assert!(exact("a").check(&mut con));
        assert!(exact("m").check(&mut con));
        assert!(exact("a").check(&mut con));
        assert!(check("osama", exact("osama")))
    }

    #[test]
    fn test_seq() {
        let mut con = default_context("Osama");
        assert!(!seq!(exact("O"), exact("k")).check(&mut con));
        assert!(seq!(exact("O"), exact("s")).check(&mut con));
        let x = seq!(exact("a"), END);
        x.check(&mut con);
    }

    #[test]
    fn test_check() {
        assert!(check(
            "Osama",
            seq!(
                exact("O"),
                exact("s"),
                exact("a"),
                exact("m"),
                exact("a"),
                END
            )
        ));
    }

    #[test]
    fn test_add() {
        assert!(check("Osama", seq!(exact("Os"), exact("ama"), END)));
    }

    #[test]
    fn test_in_range() {
        assert!(check("O", ALPHABET));
        assert!(!check("1", ALPHABET));
        assert!(!check("O", DIGIT));
    }

    #[test]
    fn test_within() {
        assert!(check("O", within("GONE")));
        assert!(!check("O", within("CAME")));
    }

    #[test]

    fn test_capture() {
        let mut k = HashMap::new();
        match_callback(
            "Osama",
            seq!(capture("1", within("GONE")), capture("2", exact("sama"))),
            |key, token| {
                k.insert(key, token.to_owned());
            },
        );
        println!("{k:?}");
    }

    #[test]
    fn test_find() {
        let mut ctx = default_context("xxxxxOsamaxxxxxCatxx");
        assert_eq!(exact("Osama").find(&mut ctx), Some("Osama"));
        assert_eq!(exact("Osama").find(&mut ctx), None);
        assert_eq!(exact("Cat").find(&mut ctx), Some("Cat"));
        assert_eq!(exact("Cat").find(&mut ctx), None);
    }

    #[test]
    fn test_find_iter() {
        let mut it = find(
            "xxxxxOsamaOsamaxxDogxxxCatxxCat",
            or!(exact("Osama"), exact("Cat")),
        );
        assert_eq!(it.next(), Some("Osama"));
        assert_eq!(it.next(), Some("Osama"));
        assert_eq!(it.next(), Some("Cat"));
        assert_eq!(it.next(), Some("Cat"));
        assert_eq!(it.next(), None);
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
    fn test_recursive() {}
}
