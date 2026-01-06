#![allow(unused_macros)]
#![allow(unused_variables)]
#![allow(dead_code)]
#![warn(clippy::all)]

/// A parser combinator library for string parsing in Rust.
/// This library provides a set of combinators to build parsers for strings.
/// It uses a context-based approach with backtracking.
use std::{
    cmp::Ordering,
    collections::HashMap,
    ops::{Add, Bound, Mul, Not, Range, RangeBounds, RangeFrom},
    ptr, slice,
    str::{self, Chars},
};

const NO_NAME_KEY: &str = "<NO-NAME>";

/// Macro to create a sequence of rules.
/// Takes multiple rules and combines them into a single sequence rule.
macro_rules! seq {
    ($e:expr) => {
      $e
    };
    ($e1:expr, $($e2:expr),+) => {
        Rule(SeqRule( $e1.0 , seq!( $( $e2 ),+ ).0 ))
    }
}

/// Macro to create an AND rule.
/// Takes multiple rules and combines them with AND logic.
macro_rules! and {
    ($e:expr) => {
        $e
    };

    ($e1:expr, $($e2:expr),+) => {
        and($e1, and!( $( $e2 ),+ ) )
    }
}

/// Macro to create an OR rule.
/// Takes multiple rules and combines them with OR logic.
macro_rules! or {
    ($e:expr) => {
        $e
    };
    ($e1:expr, $($e2:expr),+) => {
        or($e1, or!( $( $e2 ),+ ) )
    }
}

#[derive(Copy, Clone)]
/// A rule that wraps a tokenizer.
/// Provides methods to combine rules and perform parsing operations.
struct Rule<T: Tokenizer>(T);

impl<T: Tokenizer> Rule<T> {
    /// Checks if the rule matches the current context.
    fn check(&self, ctx: &mut Context) -> bool {
        self.0.check(ctx)
    }

    /// Finds the next match of the rule in the context.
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

    /// Combines this rule with another in sequence.
    fn then<RULE>(self, other: Rule<RULE>) -> Rule<SeqRule<T, RULE>>
    where
        RULE: Tokenizer,
    {
        seq!(self, other)
    }

    /// Makes this rule optional (0 or 1 occurrence).
    fn maybe(self) -> Rule<RepeatRule<T, Range<usize>>> {
        optional(self)
    }

    /// Negates this rule.
    fn not(self) -> Rule<NotRule<T>> {
        not(self)
    }

    /// Combines this rule with another using OR logic.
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
    source: &'source str,
    state: Chars<'source>,
    matches: HashMap<&'static str, Vec<String>>,
}

impl<'inputstring> Context<'inputstring> {
    /// Creates a new parsing context from the input string.
    pub fn new(text: &'inputstring str) -> Self {
        Self {
            source: text,
            state: text.chars(),
            matches: HashMap::default(),
        }
    }

    fn bot(&self) -> bool {
        ptr::eq(self.source.as_ptr(), self.state.as_str().as_ptr())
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

    /// Retrieves captured matches by key.
    pub fn get_named(&self, key: &str) -> Option<&[String]> {
        self.matches.get(key).map(Vec::as_slice)
    }
}

pub trait Tokenizer: Clone
where
    Self: Sized,
{
    /// Checks if this tokenizer matches the current context.
    fn check(&self, ctx: &mut Context) -> bool;
}

#[derive(Copy, Clone)]
/// A rule that matches any single character.
pub struct AnyRule;

impl Tokenizer for AnyRule {
    fn check(&self, ctx: &mut Context) -> bool {
        ctx.next().is_some()
    }
}

/// A rule that matches any single character.
pub const ANY: Rule<AnyRule> = Rule(AnyRule);

#[derive(Clone)]
/// A rule that matches an exact string.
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

/// Creates a rule that matches an exact string.
pub const fn exact(chr: &str) -> Rule<IsRule<'_>> {
    Rule(IsRule(chr))
}

#[derive(Clone)]
/// A rule that matches any character within a given set.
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

/// Creates a rule that matches any character within the given set.
const fn within(set: &str) -> Rule<InRule<'_>> {
    Rule(InRule(set))
}

fn without(set: &str) -> Rule<RepeatRule<AndRule<AnyRule, NotRule<InRule<'_>>>, RangeFrom<usize>>> {
    until(within(set))
}

#[derive(Clone)]
/// A rule that matches a sequence of two rules.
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
/// A rule that matches the end of the input.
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

/// A rule that matches the end of the input.
const END: Rule<EndRule> = Rule(EndRule);

#[derive(Clone)]
/// A rule that matches the beginning of the input.
pub struct BeginRule;

impl Tokenizer for BeginRule {
    fn check(&self, ctx: &mut Context) -> bool {
        ctx.bot()
    }
}

/// A rule that matches the beginning of the input.
const BEGIN: Rule<BeginRule> = Rule(BeginRule);

#[derive(Clone)]
/// A rule that matches any character within a given range.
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

/// Creates a rule that matches any character within the given range.
const fn in_range<RANGE>(range: RANGE) -> Rule<InRangeRule<RANGE>>
where
    RANGE: RangeBounds<char> + Clone,
{
    Rule(InRangeRule(range))
}

#[derive(Clone)]
/// A rule that matches either of two rules.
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

/// Creates an OR rule from two rules.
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
/// A rule that matches both rules in sequence, with backtracking.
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

/// Creates an AND rule from two rules.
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
/// A rule that negates another rule.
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

/// Creates a NOT rule from a rule.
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
/// A rule that repeats another rule a specified number of times.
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

/// Creates a repeat rule from a rule and a range.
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
    repeat(rule, 0..2)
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
/// A rule that checks a character using a validator function.
pub struct CheckCharRule<VALIDATOR>(VALIDATOR);

impl<VALIDATOR> Tokenizer for CheckCharRule<VALIDATOR>
where
    VALIDATOR: Fn(char) -> bool + Copy,
{
    fn check(&self, ctx: &mut Context) -> bool {
        let start = ctx.snapshot();
        if let Some(ch) = ctx.next()
            && self.0(ch)
        {
            return true;
        }
        ctx.restore(start);
        false
    }
}

type CharFunction = fn(char) -> bool;

/// Creates a rule that checks characters using a validator function.
fn check_char<VALIDATOR>(function: VALIDATOR) -> Rule<CheckCharRule<VALIDATOR>>
where
    VALIDATOR: Fn(char) -> bool + Clone + Copy,
{
    Rule(CheckCharRule(function))
}

#[derive(Copy, Clone)]
/// A rule that captures matched text under a named key.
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

/// Creates a named capture rule.
fn named_capture<RULE>(str: &'static str, Rule { 0: rule }: Rule<RULE>) -> Rule<CaptureRule<RULE>>
where
    RULE: Tokenizer,
{
    Rule(CaptureRule(str, rule))
}

/// Creates an unnamed capture rule.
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

/// A rule that matches any lowercase letter.
const SMALL_ALPHABET: Rule<CheckCharRule<CharFunction>> = Rule(CheckCharRule(char::is_lowercase));
/// A rule that matches any uppercase letter.
const CAPITAL_ALPHABET: Rule<CheckCharRule<CharFunction>> = Rule(CheckCharRule(char::is_uppercase));
/// A rule that matches any digit.
const DIGIT: Rule<CheckCharRule<CharFunction>> = Rule(CheckCharRule(|c| char::is_digit(c, 10)));
/// A rule that matches any letter (upper or lower case).
const ALPHABET: Rule<OrRule<CheckCharRule<CharFunction>, CheckCharRule<CharFunction>>> =
    Rule(OrRule(SMALL_ALPHABET.0, CAPITAL_ALPHABET.0));
/// A rule that matches any alphanumeric character.
const ALPHANUMERIC: Alphanumeric = Rule(OrRule(ALPHABET.0, DIGIT.0));
/// A rule that matches any symbol (non-alphanumeric).
const SYMBOL: Symbol = Rule(NotRule(ALPHANUMERIC.0));
/// A rule that matches any whitespace character.
const WHITESPACE: Rule<CheckCharRule<CharFunction>> = Rule(CheckCharRule(char::is_whitespace));
/// A rule that matches a word (one or more letters).
const WORD: Word = Rule(RepeatRule(ALPHABET.0, 1..));

/// Checks if the entire string matches the given rule.
fn check<RULE>(slice: &str, rule: Rule<RULE>) -> bool
where
    RULE: Tokenizer,
{
    let mut ctx = Context::new(slice);
    rule.check(&mut ctx)
}

/// An iterator that finds all matches of a rule in a string.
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

/// Creates an iterator that finds all matches of a rule in a string.
fn find_iterator<RULE>(str: &str, rule: Rule<RULE>) -> FindIterator<'_, RULE>
where
    RULE: Tokenizer,
{
    FindIterator::new(str, rule)
}

/// Replaces all matches of a rule in a string with a replacement string.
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

/// Extension trait for &str to provide parsing methods.
trait StrSliceExt<'string_lifetime> {
    /// Creates an iterator that finds all matches of a rule.
    fn find_iterator<RULE: Tokenizer>(
        self,
        rule: Rule<RULE>,
    ) -> FindIterator<'string_lifetime, RULE>;
    /// Replaces all matches of a rule with a replacement string.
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

    /// Combines two rules in sequence using the + operator.
    fn add(self, rhs: Rule<U>) -> Self::Output {
        Rule(SeqRule(self.0, rhs.0))
    }
}

impl<T> Not for Rule<T>
where
    T: Tokenizer,
{
    type Output = Rule<NotRule<T>>;
    /// Negates a rule using the ! operator.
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
    /// Repeats a rule using the * operator with a range.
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
    fn test_alphabet_rules() {
        assert!(check("a", SMALL_ALPHABET));
        assert!(check("A", CAPITAL_ALPHABET));
        assert!(check("1", DIGIT));
        assert!(check("a", ALPHABET));
        assert!(check("A", ALPHABET));
        assert!(check("1", ALPHANUMERIC));
        assert!(check("a", ALPHANUMERIC));
        assert!(!check("!", ALPHANUMERIC));
        assert!(check("!", SYMBOL));
        assert!(check(" ", WHITESPACE));
        assert!(check("hello", WORD));
        assert!(!check("123", WORD));
    }

    #[test]
    fn test_or_rule() {
        let rule = or!(exact("cat"), exact("dog"));
        assert!(check("cat", rule.clone()));
        assert!(check("dog", rule));
        assert!(!check("bird", or!(exact("cat"), exact("dog"))));
    }

    #[test]
    fn test_not_rule() {
        let rule = !exact("cat");
        assert!(check("dog", rule));
        assert!(!check("cat", !exact("cat")));
    }

    #[test]
    fn test_repeat_rule() {
        let rule = exact("a") * (2..4);
        assert!(check("aa", rule.clone()));
        assert!(check("aaa", rule.clone()));
        assert!(!check("a", rule.clone()));
        assert!(!check("aaaaa", rule + END));
    }

    #[test]
    fn test_optional_rule() {
        let rule = exact("a").maybe() + exact("b");
        assert!(check("ab", rule.clone()));
        assert!(check("b", rule));
    }

    #[test]
    fn test_peek() {
        let rule = peek(exact("hello")) + exact("hello");
        assert!(check("hello", rule));
        assert!(!check("world", peek(exact("hello")) + exact("world")));
    }

    #[test]
    fn test_in_range_function() {
        let rule = in_range('a'..='z');
        assert!(check("a", rule.clone()));
        assert!(check("m", rule.clone()));
        assert!(!check("A", rule));
    }

    #[test]
    fn test_named_capture() {
        let mut ctx = Context::new("hello world");
        let rule = named_capture("word", WORD);
        assert!(rule.check(&mut ctx));
        assert_eq!(ctx.get_named("word").unwrap()[0], "hello");
    }

    #[test]
    fn test_find_iterator_edge_cases() {
        let vec: Vec<_> = "aaa".find_iterator(exact("a")).collect();
        assert_eq!(vec, vec!["a", "a", "a"]);

        let vec: Vec<_> = "abc".find_iterator(exact("d")).collect();
        assert_eq!(vec, Vec::<&str>::new());
    }

    #[test]
    fn test_replace_edge_cases() {
        let result = replace("", exact("a"), "b");
        assert_eq!(result, "");

        let result = replace("aaa", exact("a"), "b");
        assert_eq!(result, "bbb");

        let result = replace("abc", exact("d"), "e");
        assert_eq!(result, "abc");
    }

    #[test]
    fn test_context_snapshot_restore() {
        let mut ctx = Context::new("test");
        let snap = ctx.snapshot();
        ctx.next();
        ctx.restore(snap);
        assert_eq!(ctx.next(), Some('t'));
    }

    #[test]
    fn test_end_and_begin() {
        assert!(check("", END));
        assert!(!check("a", END));
        assert!(check("", BEGIN));
        assert!(check("ab", BEGIN + exact("ab") + END));
    }
}
