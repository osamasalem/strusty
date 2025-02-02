#![warn(unused)]
#![warn(dead_code)]
#![feature(trait_alias)]

use core::slice;
use std::{
    ops::{Bound, RangeBounds, RangeFrom},
    str::{self, Chars},
};

type CallBack<'a> = Option<Box<dyn FnMut(&'a str, &'a str) + 'a>>;

pub struct Context<'a> {
    iter: Chars<'a>,
    capture_callback: CallBack<'a>,
    //phantom: PhantomData<&'a ()>,
}

impl<'a> Context<'a> {
    pub fn from(text: &'a str) -> Self {
        Self {
            iter: text.chars(),
            capture_callback: None,
        }
    }

    fn next(&mut self) -> Option<char> {
        self.iter.next()
    }

    fn previous(&mut self) -> Option<char> {
        self.iter.next_back()
    }

    fn snapshot(&self) -> Chars<'a> {
        self.iter.clone()
    }

    fn restore(&mut self, pos: Chars<'a>) {
        self.iter = pos;
    }

    fn add_capture_callback<T>(&mut self, fun: T)
    where
        T: FnMut(&'a str, &'a str) + 'a,
    {
        self.capture_callback = Some(Box::new(fun));
    }

    fn call_capture_callback(&mut self, key: &'static str, start: Chars<'a>) {
        if let Some(cb) = self.capture_callback.as_deref_mut() {
            let slice = Self::get_slice_between_slices(start.as_str(), self.iter.as_str());
            if let Some(slice) = slice {
                (*cb)(key, slice);
            }
        }
    }

    fn get_slice_between_slices<'u>(str1: &'u str, str2: &'u str) -> Option<&'u str> {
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
}

pub struct Rule<A>(A);

pub trait Tokenizer {
    fn check(&self, ctx: &mut Context) -> bool;

    /*
    fn wrap(self) -> Rule<Self> {
        Rule(self)
    }

    fn maybe(self) -> RepeatRule<Self, impl RangeBounds<usize>> {
        optional(self)
    }

    fn negated(self) -> NotRule<Self> {
        not(self)
    }

    fn then<A>(self, other: A) -> SeqRule<Self, A>
    where
        A: Tokenizer,
    {
        seq(self, other)
    }

    fn or<A>(self, other: A) -> OrRule<Self, A>
    where
        A: Tokenizer,
    {
        or(self, other)
    }
    */
}

/*
struct Rule<A>(A)
where
    A: Tokenizer;

impl<A> Rule<A>
where
    A: Tokenizer,
{
    fn check(&self, ctx: &mut Context) -> bool {
        self.0.check(ctx)
    }

    fn consume(self) -> A {
        self.0
    }
}

*/

pub struct AnyRule;

impl Tokenizer for AnyRule {
    fn check(&self, ctx: &mut Context) -> bool {
        ctx.next().is_some()
    }
}

pub const ANY: AnyRule = AnyRule;

/*
macro_rules! impl_ops {
    ($name:ty) => {
        impl<A> Add<A> for $name
        where
            A: Tokenizer,
        {
            fn add(self, rhs: A) -> Self::Output {
                seq(self, rhs)
            }
            type Output = SeqRule<$name, A>;
        }

        impl<A> BitOr<A> for $name
        where
            A: Tokenizer,
        {
            type Output = OrRule<$name, A>;
            fn bitor(self, rhs: A) -> Self::Output {
                or(self, rhs)
            }
        }

        impl Not for $name {
            type Output = NotRule<$name>;
            fn not(self) -> Self::Output {
                NotRule(self)
            }
        }
    };
}

*/

//impl_ops!(AnyRule);

pub struct IsRule<'a>(&'a str);

//impl_ops!(IsRule);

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

pub const fn exact(ch: &str) -> IsRule {
    IsRule(ch)
}

pub struct InRule<'a>(&'a str);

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

pub const fn within(set: &str) -> InRule {
    InRule(set)
}

pub struct SeqRule<A, B>(A, B);

impl<A, B> Tokenizer for SeqRule<A, B>
where
    A: Tokenizer,
    B: Tokenizer,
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

const fn seq<A, B>(a: A, b: B) -> SeqRule<A, B>
where
    A: Tokenizer,
    B: Tokenizer,
{
    SeqRule(a, b)
}

macro_rules! seq {
    ($e:expr) => {
      $e
    };
    ($e1:expr, $($e2:expr),+) => {
        seq( $e1 , seq!( $( $e2 ),+ ) )
    }
}

/*
impl<A, B> Add<Rule<B>> for Rule<A>
where
    A: Tokenizer,
    B: Tokenizer,
{
    type Output = Rule<SeqRule<A, B>>;
    fn add(self, rhs: Rule<B>) -> Self::Output {
        seq!(self, rhs)
    }
}
*/
pub struct EndRule;

//impl_ops!(EndRule);

impl Tokenizer for EndRule {
    fn check(&self, ctx: &mut Context) -> bool {
        ctx.next().is_some()
    }
}

pub const END: EndRule = EndRule;

pub struct BeginRule;

impl Tokenizer for BeginRule {
    fn check(&self, ctx: &mut Context) -> bool {
        ctx.previous().is_some()
    }
}

pub const BEGIN: BeginRule = BeginRule;

pub struct InRangeRule<A>(A);

impl<A> Tokenizer for InRangeRule<A>
where
    A: RangeBounds<char>,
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

pub const fn in_range<A>(range: A) -> InRangeRule<A>
where
    A: RangeBounds<char>,
{
    InRangeRule(range)
}

pub struct OrRule<A, B>(A, B);

impl<A, B> Tokenizer for OrRule<A, B>
where
    A: Tokenizer,
    B: Tokenizer,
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

pub const fn or<A, B>(a: A, b: B) -> OrRule<A, B>
where
    A: Tokenizer,
    B: Tokenizer,
{
    OrRule(a, b)
}

macro_rules! or {
    ($e:expr) => {
        $e
    };
    ($e1:expr, $($e2:expr),+) => {
        or($e1, or!( $( $e2 ),+ ) )
    }
}

struct AndRule<A, B>(A, B);

impl<A, B> Tokenizer for AndRule<A, B>
where
    A: Tokenizer,
    B: Tokenizer,
{
    fn check(&self, ctx: &mut Context) -> bool {
        self.0.check(ctx) || self.1.check(ctx)
    }
}

const fn and<A, B>(a: A, b: B) -> AndRule<A, B>
where
    A: Tokenizer,
    B: Tokenizer,
{
    AndRule(a, b)
}

macro_rules! and {
    ($e:expr) => {
        $e
    };
    ($e1:expr, $($e2:expr),+) => {
        and($e1, and!( $( $e2 ),+ ) )
    }
}

/*
impl<A, B> BitOr<Rule<B>> for Rule<A>
where
    A: Tokenizer,
    B: Tokenizer,
{
    type Output = Rule<OrRule<A, B>>;
    fn bitor(self, rhs: Rule<B>) -> Self::Output {
        or!(self, rhs)
    }
}
*/

pub struct NotRule<A>(A);

impl<A> Tokenizer for NotRule<A>
where
    A: Tokenizer,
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

const fn not<A>(a: A) -> NotRule<A>
where
    A: Tokenizer,
{
    NotRule(a)
}

const fn translate_bound(b: Bound<&usize>) -> usize {
    match b {
        Bound::Excluded(0) => 0,
        Bound::Excluded(x) => *x - 1,
        Bound::Unbounded => 1000,
        Bound::Included(x) => *x,
    }
}

struct RepeatRule<A, R>(A, R);

impl<A, R> Tokenizer for RepeatRule<A, R>
where
    A: Tokenizer,
    R: RangeBounds<usize>,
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

const fn repeat<A, R>(rule: A, rng: R) -> RepeatRule<A, R>
where
    A: Tokenizer,
    R: RangeBounds<usize>,
{
    RepeatRule(rule, rng)
}

const fn once<A>(rule: A) -> RepeatRule<A, impl RangeBounds<usize>>
where
    A: Tokenizer,
{
    repeat(rule, 1..1)
}

const fn optional<A>(rule: A) -> RepeatRule<A, impl RangeBounds<usize>>
where
    A: Tokenizer,
{
    repeat(rule, 0..1)
}

const fn one_or_more<A>(rule: A) -> RepeatRule<A, RangeFrom<usize>>
where
    A: Tokenizer,
{
    repeat(rule, 1..)
}

const fn zero_or_more<A>(rule: A) -> RepeatRule<A, impl RangeBounds<usize>>
where
    A: Tokenizer,
{
    repeat(rule, 0..)
}

pub struct CheckCharRule<A>(A);

impl<A> Tokenizer for CheckCharRule<A>
where
    A: Fn(char) -> bool,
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

pub const fn check_char<A>(f: A) -> CheckCharRule<A>
where
    A: Fn(char) -> bool,
{
    CheckCharRule(f)
}

struct CaptureRule<A>(&'static str, A);

impl<A> Tokenizer for CaptureRule<A>
where
    A: Tokenizer,
{
    fn check(&self, ctx: &mut Context) -> bool {
        let start = ctx.snapshot();
        if self.1.check(ctx) {
            ctx.call_capture_callback(self.0, start);
            return true;
        }
        ctx.restore(start);
        false
    }
}

pub const fn capture<A>(str: &'static str, r: A) -> CaptureRule<A>
where
    A: Tokenizer,
{
    CaptureRule(str, r)
}

//const SMALL_ALPHABET: InRangeRule<RangeInclusive<char>> = in_range('a'..='z');
pub const SMALL_ALPHABET: CheckCharRule<CharFunction> = check_char(char::is_lowercase);

pub const CAPITAL_ALPHABET: CheckCharRule<CharFunction> = check_char(char::is_uppercase);

pub const DIGIT: CheckCharRule<CharFunction> = check_char(|c| char::is_digit(c, 10));

pub const ALPHABET: OrRule<CheckCharRule<CharFunction>, CheckCharRule<CharFunction>> =
    or(SMALL_ALPHABET, CAPITAL_ALPHABET);

type AlphabetRule = OrRule<
    OrRule<CheckCharRule<CharFunction>, CheckCharRule<CharFunction>>,
    CheckCharRule<CharFunction>,
>;

pub const ALPHANUMERIC: AlphabetRule = or(ALPHABET, DIGIT);

pub const SYMBOL: NotRule<
    OrRule<
        OrRule<CheckCharRule<CharFunction>, CheckCharRule<CharFunction>>,
        CheckCharRule<CharFunction>,
    >,
> = not(ALPHANUMERIC);

pub const WHITESPACE: CheckCharRule<CharFunction> = check_char(char::is_whitespace);

pub const WORD: RepeatRule<
    OrRule<CheckCharRule<fn(char) -> bool>, CheckCharRule<fn(char) -> bool>>,
    std::ops::RangeFrom<usize>,
> = one_or_more(ALPHABET);

fn check<A>(str: &str, a: A) -> bool
where
    A: Tokenizer,
{
    let mut ctx = Context::from(str);
    a.check(&mut ctx)
}

fn match_callback<'a, A, F>(str: &'a str, a: A, fun: F) -> bool
where
    A: Tokenizer,
    F: FnMut(&'a str, &'a str) + 'a,
{
    let mut ctx = Context::from(str);
    ctx.add_capture_callback(fun);
    a.check(&mut ctx)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_context_next() {
        let l = "ooo";
        l.chars().next();
        let mut con = Context::from("Osama");

        assert_eq!(con.next(), Some('O'));

        assert_eq!(con.next(), Some('s'));

        assert_eq!(con.next(), Some('a'));

        assert_eq!(con.next(), Some('m'));

        assert_eq!(con.next(), Some('a'));

        assert_eq!(con.next(), None);
    }

    #[test]
    fn test_exact() {
        let mut con = Context::from("Osama");
        assert!(exact("O").check(&mut con));
        assert!(exact("s").check(&mut con));
        assert!(exact("a").check(&mut con));
        assert!(exact("m").check(&mut con));
        assert!(exact("a").check(&mut con));
        assert!(check("osama", exact("osama")))
    }

    #[test]
    fn test_seq() {
        let mut con = Context::from("Osama");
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
        let mut k = vec![];
        match_callback(
            "Osama",
            seq!(capture("1", within("GONE")), capture("2", exact("sama"))),
            |x, y| {
                println!("{x:?} {y:?}");
                k.push(y.to_owned());
            },
        );
    }
}
