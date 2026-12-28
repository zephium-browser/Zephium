//! Compiled regexes can take up large amounts of memory. To reduce the overall memory footprint of
//! the [`crate::Engine`], infrequently used regexes can be discarded. The [`RegexManager`] is
//! responsible for managing the storage of regexes used by filters.

use crate::filters::network::{NetworkFilterMask, NetworkFilterMaskHelper};

use regex::Regex;
use regex_automata::nfa::thompson::backtrack::{self, BoundedBacktracker};
use regex_automata::nfa::thompson::pikevm::{self, PikeVM};
use regex_automata::nfa::thompson::{self, WhichCaptures};
use regex_automata::util::prefilter::Prefilter;
use regex_automata::util::syntax;
use regex_automata::{Input, MatchKind};
use std::cell::RefCell;
use std::sync::{Arc, LazyLock};

use std::collections::HashMap;
use std::fmt;
use std::time::Duration;

#[cfg(test)]
#[cfg(not(target_arch = "wasm32"))]
use mock_instant::thread_local::Instant;
#[cfg(not(test))]
#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;

#[cfg(target_arch = "wasm32")]
#[derive(Clone, Copy)]
pub struct Instant;
#[cfg(target_arch = "wasm32")]
impl Instant {
    pub fn now() -> Self {
        Self
    }
}

/// `*const NetworkFilter` could technically leak across threads through `RegexDebugEntry::id`, but
/// it's disguised as a unique identifier and not intended to be dereferenced.
unsafe impl Send for RegexManager {}

const DEFAULT_CLEAN_UP_INTERVAL: Duration = Duration::from_secs(30);
const DEFAULT_DISCARD_UNUSED_TIME: Duration = Duration::from_secs(180);

/// Reports [`RegexManager`] metrics that may be useful for creating an optimized
/// [`RegexManagerDiscardPolicy`].
#[cfg(feature = "debug-info")]
pub struct RegexDebugInfo {
    /// Information about each regex contained in the [`RegexManager`].
    pub regex_data: Vec<RegexDebugEntry>,
    /// Total count of compiled regexes.
    pub compiled_regex_count: usize,
}

/// Describes metrics about a single regex from the [`RegexManager`].
#[cfg(feature = "debug-info")]
pub struct RegexDebugEntry {
    /// Id for this particular regex, which is constant and unique for its lifetime.
    ///
    /// Note that there are no guarantees about a particular id's constancy or uniqueness beyond
    /// the lifetime of a corresponding regex.
    pub id: u64,
    /// A string representation of this regex, if available. It may be `None` if the regex has been
    /// cleaned up to conserve memory.
    pub regex: Option<String>,
    /// When this regex was last used.
    pub last_used: Instant,
    /// How many times this regex has been used.
    pub usage_count: usize,
}

#[derive(Debug, Clone)]
pub enum CompiledRegex {
    Compiled(PreparedRegex, Arc<str>),
    CompiledSet(PreparedRegex, Arc<[String]>),
    MatchAll,
    RegexParsingError(PrepareError),
}

/// Why a pattern has no prepared regex.
#[derive(Debug, Clone, Copy)]
pub enum PrepareError {
    Syntax,
    /// Past the size limit, or a look-around this build cannot search.
    Automaton,
}

/// One automaton and its literal prefilter, and nothing per search: what a
/// search writes to is the thread's and shared by every regex, so a regex that
/// has been used costs no more than one that has not.
#[derive(Debug, Clone)]
pub struct PreparedRegex {
    backtracker: BoundedBacktracker,
}

#[derive(Default)]
struct Scratch {
    backtracker: Option<backtrack::Cache>,
    pikevm: Option<pikevm::Cache>,
}

impl PreparedRegex {
    fn build(
        patterns: &[&str],
        size_limit_bytes: usize,
        search_bytes: usize,
    ) -> Result<Self, PrepareError> {
        let syntax = syntax::Config::new().unicode(false).utf8(false);
        let hirs = syntax::parse_many_with(patterns, &syntax).map_err(|_| PrepareError::Syntax)?;
        let nfa = thompson::Compiler::new()
            .configure(
                thompson::Config::new()
                    .utf8(false)
                    .nfa_size_limit(Some(size_limit_bytes))
                    .which_captures(WhichCaptures::None),
            )
            .build_many_from_hir(&hirs)
            .map_err(|_| PrepareError::Automaton)?;
        // Every pattern anchored at the start tries one place only.
        let prefilter = if nfa.is_always_start_anchored() {
            None
        } else {
            let kind = match hirs.len() {
                1 => MatchKind::LeftmostFirst,
                _ => MatchKind::All,
            };
            Prefilter::from_hirs_prefix(kind, &hirs)
        };
        let backtracker = BoundedBacktracker::builder()
            .configure(
                BoundedBacktracker::config()
                    .prefilter(prefilter)
                    .visited_capacity(search_bytes),
            )
            .build_from_nfa(nfa)
            .map_err(|_| PrepareError::Automaton)?;
        Ok(Self { backtracker })
    }

    fn is_match(&self, haystack: &[u8]) -> bool {
        thread_local! {
            static SCRATCH: RefCell<Scratch> = RefCell::default();
        }
        SCRATCH
            .try_with(|scratch| match scratch.try_borrow_mut() {
                Ok(mut scratch) => self.is_match_with(&mut scratch, haystack),
                Err(_) => self.is_match_with(&mut Scratch::default(), haystack),
            })
            .unwrap_or_else(|_| self.is_match_with(&mut Scratch::default(), haystack))
    }

    fn is_match_with(&self, scratch: &mut Scratch, haystack: &[u8]) -> bool {
        let input = Input::new(haystack);
        if haystack.len() <= self.backtracker.max_haystack_len() {
            let cache = match &mut scratch.backtracker {
                Some(cache) => {
                    cache.reset(&self.backtracker);
                    cache
                }
                empty => empty.insert(self.backtracker.create_cache()),
            };
            if let Ok(found) = self.backtracker.try_is_match(cache, input.clone()) {
                return found;
            }
        }
        // A long address against a large automaton: slower, never refused.
        let Ok(pikevm) = PikeVM::builder()
            .configure(
                PikeVM::config().prefilter(self.backtracker.get_config().get_prefilter().cloned()),
            )
            .build_from_nfa(self.backtracker.get_nfa().clone())
        else {
            return false;
        };
        let cache = match &mut scratch.pikevm {
            Some(cache) => {
                cache.reset(&pikevm);
                cache
            }
            empty => empty.insert(pikevm.create_cache()),
        };
        pikevm.is_match(cache, input)
    }
}

impl CompiledRegex {
    pub fn is_match(&self, pattern: &str) -> bool {
        match &self {
            CompiledRegex::MatchAll => true, // simple case for matching everything, e.g. for empty filter
            CompiledRegex::RegexParsingError(_e) => false, // no match if regex didn't even compile
            CompiledRegex::Compiled(r, _) | CompiledRegex::CompiledSet(r, _) => {
                r.is_match(pattern.as_bytes())
            }
        }
    }
}

impl fmt::Display for CompiledRegex {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match &self {
            CompiledRegex::MatchAll => write!(f, ".*"), // simple case for matching everything, e.g. for empty filter
            CompiledRegex::RegexParsingError(_e) => write!(f, "ERROR"), // no match if regex didn't even compile
            CompiledRegex::Compiled(_, pattern) => write!(f, "{pattern}"),
            CompiledRegex::CompiledSet(_, patterns) => write!(f, "{}", patterns.join(" | ")),
        }
    }
}

struct RegexEntry {
    regex: Option<CompiledRegex>,
    last_used: Instant,
    usage_count: usize,
}

/// Used for customization of regex discarding behavior in the [`RegexManager`].
pub struct RegexManagerDiscardPolicy {
    /// The [`RegexManager`] will check for and cleanup unused filters on this interval.
    pub cleanup_interval: Duration,
    /// The [`RegexManager`] will discard a regex if it hasn't been used for this much time.
    pub discard_unused_time: Duration,
}

impl Default for RegexManagerDiscardPolicy {
    fn default() -> Self {
        Self {
            cleanup_interval: DEFAULT_CLEAN_UP_INTERVAL,
            discard_unused_time: DEFAULT_DISCARD_UNUSED_TIME,
        }
    }
}

type RandomState = std::hash::BuildHasherDefault<seahash::SeaHasher>;

/// A manager that creates and stores all regular expressions used by filters.
/// Rarely used entries are discarded to save memory.
///
/// The [`RegexManager`] is not thread safe, so any access to it must be synchronized externally.
pub struct RegexManager {
    map: HashMap<u64, RegexEntry, RandomState>,
    compiled_regex_count: usize,
    omitted_regex_count: usize,
    prepared_pattern_bytes: usize,
    largest_prepared_regex_patterns: usize,
    largest_prepared_regex_pattern_bytes: usize,
    prepared_regex_size_limit_bytes: usize,
    prepared_regex_dfa_size_limit_bytes: usize,
    max_filter_checks_per_request: usize,
    // Zephium's synchronous native request adapter freezes the complete
    // matcher on a worker. Frozen lookups never compile, discard, or mutate
    // usage metadata on the UI callback path.
    frozen: bool,
    now: Instant,
    #[cfg_attr(target_arch = "wasm32", allow(unused))]
    last_cleanup: Instant,
    discard_policy: RegexManagerDiscardPolicy,
}

impl Default for RegexManager {
    fn default() -> Self {
        Self {
            map: Default::default(),
            compiled_regex_count: 0,
            omitted_regex_count: 0,
            prepared_pattern_bytes: 0,
            largest_prepared_regex_patterns: 0,
            largest_prepared_regex_pattern_bytes: 0,
            prepared_regex_size_limit_bytes: 0,
            prepared_regex_dfa_size_limit_bytes: 0,
            max_filter_checks_per_request: 0,
            frozen: false,
            now: Instant::now(),
            last_cleanup: Instant::now(),
            discard_policy: Default::default(),
        }
    }
}

fn make_regexp<'a, FiltersIter>(mask: NetworkFilterMask, filters: FiltersIter) -> CompiledRegex
where
    FiltersIter: Iterator<Item = &'a str> + ExactSizeIterator,
{
    compile_regex(
        filters,
        mask.is_right_anchor(),
        mask.is_left_anchor(),
        mask.is_complete_regex(),
    )
}

fn make_regexp_bounded<'a, FiltersIter>(
    mask: NetworkFilterMask,
    filters: FiltersIter,
    size_limit_bytes: usize,
    dfa_size_limit_bytes: usize,
) -> CompiledRegex
where
    FiltersIter: Iterator<Item = &'a str> + ExactSizeIterator,
{
    compile_regex_bounded(
        filters,
        mask.is_right_anchor(),
        mask.is_left_anchor(),
        mask.is_complete_regex(),
        size_limit_bytes,
        dfa_size_limit_bytes,
    )
}

/// Whether a rule's regex compiles within these limits exactly as runtime
/// preparation compiles it, so admission can leave out a rule that would
/// otherwise fail the whole matcher. A rule that needs no regex compiles.
pub fn regex_compiles_within(
    mask: NetworkFilterMask,
    patterns: &[&str],
    size_limit_bytes: usize,
    dfa_size_limit_bytes: usize,
) -> bool {
    if !mask.is_regex() && !mask.is_complete_regex() {
        return true;
    }
    // Compilation slices a complete regex's slashes off unchecked.
    if mask.is_complete_regex()
        && patterns.iter().any(|pattern| {
            pattern.len() < 2 || !pattern.starts_with('/') || !pattern.ends_with('/')
        })
    {
        return false;
    }
    !matches!(
        make_regexp_bounded(
            mask,
            patterns.iter().copied(),
            size_limit_bytes,
            dfa_size_limit_bytes
        ),
        CompiledRegex::RegexParsingError(_)
    )
}

/// Compiles a filter pattern to a regex. This is only performed *lazily* for
/// filters containing at least a * or ^ symbol. Because Regexes are expansive,
/// we try to convert some patterns to plain filters.
#[allow(clippy::trivial_regex)]
pub(crate) fn compile_regex<'a, I>(
    filters: I,
    is_right_anchor: bool,
    is_left_anchor: bool,
    is_complete_regex: bool,
) -> CompiledRegex
where
    I: Iterator<Item = &'a str> + ExactSizeIterator,
{
    const DEFAULT_REGEX_SIZE_LIMIT: usize = 10 * 1024 * 1024;
    const DEFAULT_REGEX_DFA_SIZE_LIMIT: usize = 2 * 1024 * 1024;
    compile_regex_bounded(
        filters,
        is_right_anchor,
        is_left_anchor,
        is_complete_regex,
        DEFAULT_REGEX_SIZE_LIMIT,
        DEFAULT_REGEX_DFA_SIZE_LIMIT,
    )
}

fn compile_regex_bounded<'a, I>(
    filters: I,
    is_right_anchor: bool,
    is_left_anchor: bool,
    is_complete_regex: bool,
    size_limit_bytes: usize,
    dfa_size_limit_bytes: usize,
) -> CompiledRegex
where
    I: Iterator<Item = &'a str> + ExactSizeIterator,
{
    // Escape special regex characters: |.$+?{}()[]\
    static SPECIAL_RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"([\|\.\$\+\?\{\}\(\)\[\]])").unwrap());
    // * can match anything
    static WILDCARD_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\*").unwrap());
    // ^ can match any separator or the end of the pattern
    static ANCHOR_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\^(.)").unwrap());
    // ^ can match any separator or the end of the pattern
    static ANCHOR_RE_EOL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\^$").unwrap());

    let mut escaped_patterns = Vec::with_capacity(filters.len());
    for filter_str in filters {
        // If any filter is empty, the entire set matches anything
        if filter_str.is_empty() {
            return CompiledRegex::MatchAll;
        }
        if is_complete_regex {
            // unescape unrecognised escaping sequences, otherwise a normal regex
            let unescaped = filter_str[1..filter_str.len() - 1]
                .replace("\\/", "/")
                .replace("\\:", ":");

            escaped_patterns.push(unescaped);
        } else {
            let repl = SPECIAL_RE.replace_all(filter_str, "\\$1");
            let repl = WILDCARD_RE.replace_all(&repl, ".*");
            // in adblock rules, '^' is a separator.
            // The separator character is anything but a letter, a digit, or one of the following: _ - . %
            let repl = ANCHOR_RE.replace_all(&repl, "(?:[^\\w\\d\\._%-])$1");
            let repl = ANCHOR_RE_EOL.replace_all(&repl, "(?:[^\\w\\d\\._%-]|$)");

            // Should match start or end of url
            let left_anchor = if is_left_anchor { "^" } else { "" };
            let right_anchor = if is_right_anchor { "$" } else { "" };
            let filter = format!("{left_anchor}{repl}{right_anchor}");

            escaped_patterns.push(filter);
        }
    }

    if escaped_patterns.is_empty() {
        CompiledRegex::MatchAll
    } else if escaped_patterns.len() == 1 {
        let pattern: Arc<str> = Arc::from(escaped_patterns.swap_remove(0));
        match PreparedRegex::build(&[&*pattern], size_limit_bytes, dfa_size_limit_bytes) {
            Ok(compiled) => CompiledRegex::Compiled(compiled, pattern),
            Err(e) => CompiledRegex::RegexParsingError(e),
        }
    } else {
        let patterns: Arc<[String]> = Arc::from(escaped_patterns);
        let borrowed: Vec<&str> = patterns.iter().map(String::as_str).collect();
        match PreparedRegex::build(&borrowed, size_limit_bytes, dfa_size_limit_bytes) {
            Ok(compiled) => CompiledRegex::CompiledSet(compiled, patterns),
            Err(e) => CompiledRegex::RegexParsingError(e),
        }
    }
}

#[cfg(test)]
impl CompiledRegex {
    /// Already escaped patterns compiled as one set, as preparation compiles them.
    pub(crate) fn prepared_set(patterns: &[&str]) -> Self {
        const SIZE_LIMIT: usize = 10 * 1024 * 1024;
        let compiled =
            PreparedRegex::build(patterns, SIZE_LIMIT, SIZE_LIMIT).expect("test patterns compile");
        let patterns: Arc<[String]> = patterns.iter().map(|p| p.to_string()).collect();
        CompiledRegex::CompiledSet(compiled, patterns)
    }
}

#[cfg(test)]
mod prepared_engine_tests {
    use super::*;

    #[test]
    fn prepared_regexes_keep_one_automaton_without_capture_slots() {
        let compile = |patterns: &[&str]| {
            make_regexp_bounded(
                NetworkFilterMask::IS_REGEX,
                patterns.iter().copied(),
                1024 * 1024,
                1024,
            )
        };
        let CompiledRegex::Compiled(single, _) = compile(&["/ads/*.js^"]) else {
            panic!("one pattern compiles to one regex");
        };
        let CompiledRegex::CompiledSet(set, _) = compile(&["/ads/*.js^", "/track/*^"]) else {
            panic!("several patterns compile to one set");
        };
        for regex in [single, set] {
            assert_eq!(regex.backtracker.get_nfa().group_info().all_group_len(), 0);
            assert_eq!(regex.backtracker.get_config().get_visited_capacity(), 1024);
        }
    }

    /// Every search path: the prefilter, the bounded one, and the one for
    /// addresses past its bound, with one scratch for all of them.
    #[test]
    fn prepared_regexes_agree_with_regex_bytes_at_every_length() {
        let sets: &[&[&str]] = &[
            &[r"/ads/.*\.js(?:[^\w\d\._%-]|$)"],
            &[r"^https?://[a-z]{2,8}\.example/(a|b)+c$"],
            &[
                r"banner",
                r"/pixel\?.*id=[0-9]+(?:[^\w\d\._%-])x",
                r"\.gif$",
            ],
            &[r"(?-u:\xff)", r"[^a]b\b"],
            &[r"^$", r"zz$"],
        ];
        let heads = [
            "",
            "https://cdn.example/ads/a.js",
            "https://cdn.example/ababc",
            "https://cdn.example/pixel?q=1&id=42&x",
            "x/banner",
            "cb",
            "zz",
        ];
        for patterns in sets {
            let expected = regex::bytes::RegexSetBuilder::new(*patterns)
                .unicode(false)
                .build()
                .unwrap();
            let compiled = PreparedRegex::build(patterns, 1024 * 1024, 256).unwrap();
            for fill in [0, 1, 20, 300, 9_000] {
                for head in heads {
                    for text in [
                        format!("{head}{}", "ab/".repeat(fill)),
                        format!("{}{head}", "ab/".repeat(fill)),
                    ] {
                        assert_eq!(
                            compiled.is_match(text.as_bytes()),
                            expected.is_match(text.as_bytes()),
                            "{patterns:?} on {} bytes from {head:?}",
                            text.len()
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn prepared_regexes_match_as_regex_bytes_does() {
        let compiled = make_regexp_bounded(
            NetworkFilterMask::IS_REGEX | NetworkFilterMask::IS_LEFT_ANCHOR,
            ["/ads/*.js^"].into_iter(),
            1024 * 1024,
            1024 * 1024,
        );
        assert!(matches!(compiled, CompiledRegex::Compiled(..)));
        assert!(compiled.is_match("/ads/banner.js?x"));
        assert!(compiled.is_match("/ads/banner.js"));
        assert!(!compiled.is_match("/ads/banner.json"));
        assert!(!compiled.is_match("x/ads/banner.js"));
        // Bytes syntax: non-UTF-8 classes compile, as they do with regex::bytes.
        assert!(!matches!(
            make_regexp_bounded(
                NetworkFilterMask::IS_COMPLETE_REGEX,
                [r"/(?-u:\xff)/"].into_iter(),
                1024 * 1024,
                1024 * 1024
            ),
            CompiledRegex::RegexParsingError(_)
        ));
    }
}

impl RegexManager {
    pub(crate) fn contains(&self, key: u64) -> bool {
        self.map.contains_key(&key)
    }

    pub(crate) fn prepare<'a, FiltersIter>(
        &mut self,
        mask: NetworkFilterMask,
        filters: FiltersIter,
        key: u64,
        size_limit_bytes: usize,
        dfa_size_limit_bytes: usize,
    ) -> Result<(), ()>
    where
        FiltersIter: Iterator<Item = &'a str> + ExactSizeIterator,
    {
        debug_assert!(!self.frozen);
        if (!mask.is_regex() && !mask.is_complete_regex()) || self.map.contains_key(&key) {
            return Ok(());
        }
        let regex = make_regexp_bounded(mask, filters, size_limit_bytes, dfa_size_limit_bytes);
        // A regex past the limits, often several rules the optimizer merged,
        // is kept as one that never matches and counted, so it cannot fail
        // the whole matcher; frozen lookups still find it prepared.
        if matches!(regex, CompiledRegex::RegexParsingError(_)) {
            self.omitted_regex_count += 1;
        } else {
            self.compiled_regex_count += 1;
        }
        self.map.insert(
            key,
            RegexEntry {
                regex: Some(regex),
                last_used: self.now,
                usage_count: 0,
            },
        );
        Ok(())
    }

    pub(crate) fn freeze(&mut self) {
        debug_assert!(self.map.values().all(|entry| entry.regex.is_some()));
        self.frozen = true;
    }

    pub(crate) fn is_frozen(&self) -> bool {
        self.frozen
    }

    pub(crate) fn compiled_regex_count(&self) -> usize {
        self.compiled_regex_count
    }

    pub(crate) fn omitted_regex_count(&self) -> usize {
        self.omitted_regex_count
    }

    pub(crate) fn prepared_pattern_bytes(&self) -> usize {
        self.prepared_pattern_bytes
    }

    pub(crate) fn largest_prepared_regex_patterns(&self) -> usize {
        self.largest_prepared_regex_patterns
    }

    pub(crate) fn largest_prepared_regex_pattern_bytes(&self) -> usize {
        self.largest_prepared_regex_pattern_bytes
    }

    pub(crate) fn prepared_regex_size_limit_bytes(&self) -> usize {
        self.prepared_regex_size_limit_bytes
    }

    pub(crate) fn prepared_regex_dfa_size_limit_bytes(&self) -> usize {
        self.prepared_regex_dfa_size_limit_bytes
    }

    pub(crate) fn max_filter_checks_per_request(&self) -> usize {
        self.max_filter_checks_per_request
    }

    pub(crate) fn set_prepared_metrics(
        &mut self,
        pattern_bytes: usize,
        largest_regex_patterns: usize,
        largest_regex_pattern_bytes: usize,
        regex_size_limit_bytes: usize,
        regex_dfa_size_limit_bytes: usize,
        max_filter_checks_per_request: usize,
    ) {
        debug_assert!(!self.frozen);
        self.prepared_pattern_bytes = pattern_bytes;
        self.largest_prepared_regex_patterns = largest_regex_patterns;
        self.largest_prepared_regex_pattern_bytes = largest_regex_pattern_bytes;
        self.prepared_regex_size_limit_bytes = regex_size_limit_bytes;
        self.prepared_regex_dfa_size_limit_bytes = regex_dfa_size_limit_bytes;
        self.max_filter_checks_per_request = max_filter_checks_per_request;
    }

    /// Check whether or not a regex network filter matches a certain URL pattern, using the
    /// [`RegexManager`]'s managed regex storage.
    pub fn matches<'a, FiltersIter>(
        &mut self,
        mask: NetworkFilterMask,
        filters: FiltersIter,
        key: u64,
        pattern: &str,
    ) -> bool
    where
        FiltersIter: Iterator<Item = &'a str> + ExactSizeIterator,
    {
        if !mask.is_regex() && !mask.is_complete_regex() {
            return true;
        }
        if self.frozen {
            return self
                .map
                .get(&key)
                .and_then(|entry| entry.regex.as_ref())
                .is_some_and(|regex| regex.is_match(pattern));
        }
        use std::collections::hash_map::Entry;
        match self.map.entry(key) {
            Entry::Occupied(mut e) => {
                let v = e.get_mut();
                v.usage_count += 1;
                v.last_used = self.now;
                if v.regex.is_none() {
                    // A discarded entry, recreate it:
                    v.regex = Some(make_regexp(mask, filters));
                    self.compiled_regex_count += 1;
                }
                v.regex.as_ref().unwrap().is_match(pattern)
            }
            Entry::Vacant(e) => {
                self.compiled_regex_count += 1;
                let new_entry = RegexEntry {
                    regex: Some(make_regexp(mask, filters)),
                    last_used: self.now,
                    usage_count: 1,
                };
                e.insert(new_entry)
                    .regex
                    .as_ref()
                    .unwrap()
                    .is_match(pattern)
            }
        }
    }

    /// The [`RegexManager`] is just a struct and doesn't manage any worker threads, so this method
    /// must be called periodically to ensure that it can track usage patterns of regexes over
    /// time. This method will handle periodically discarding filters if necessary.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn update_time(&mut self) {
        if self.frozen {
            return;
        }
        self.now = Instant::now();
        if !self.discard_policy.cleanup_interval.is_zero()
            && self.now - self.last_cleanup >= self.discard_policy.cleanup_interval
        {
            self.last_cleanup = self.now;
            self.cleanup();
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn cleanup(&mut self) {
        if self.frozen {
            return;
        }
        let now = self.now;
        for v in self.map.values_mut() {
            if now - v.last_used >= self.discard_policy.discard_unused_time {
                // Discard the regex to save memory.
                v.regex = None;
            }
        }
    }

    /// Customize the discard behavior of this [`RegexManager`].
    pub fn set_discard_policy(&mut self, new_discard_policy: RegexManagerDiscardPolicy) {
        if self.frozen {
            return;
        }
        self.discard_policy = new_discard_policy;
    }

    /// Discard one regex, identified by its id from a [`RegexDebugEntry`].
    #[cfg(feature = "debug-info")]
    pub fn discard_regex(&mut self, regex_id: u64) {
        if self.frozen {
            return;
        }
        self.map
            .iter_mut()
            .filter(|(k, _)| { **k } == regex_id)
            .for_each(|(_, v)| {
                v.regex = None;
            });
    }

    #[cfg(feature = "debug-info")]
    pub(crate) fn get_debug_regex_data(&self) -> Vec<RegexDebugEntry> {
        use itertools::Itertools;
        self.map
            .iter()
            .map(|(k, e)| RegexDebugEntry {
                id: { *k },
                regex: e.regex.as_ref().map(|x| x.to_string()),
                last_used: e.last_used,
                usage_count: e.usage_count,
            })
            .collect_vec()
    }

    #[cfg(feature = "debug-info")]
    pub(crate) fn get_compiled_regex_count(&self) -> usize {
        self.compiled_regex_count
    }

    /// Collect metrics that may be useful for creating an optimized [`RegexManagerDiscardPolicy`].
    #[cfg(feature = "debug-info")]
    pub fn get_debug_info(&self) -> RegexDebugInfo {
        RegexDebugInfo {
            regex_data: self.get_debug_regex_data(),
            compiled_regex_count: self.get_compiled_regex_count(),
        }
    }
}

#[cfg(test)]
#[path = "../tests/unit/regex_manager.rs"]
mod unit_tests;
