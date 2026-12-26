//! Suwayomi's `condition`, `filter` and `order`: worked out over the rows the index lists, which are few enough. As in
//! SQL, a comparison with a value that is not there does not hold (`distinctFrom` is the one that takes it into account).

use super::library::{Category, Chapter, Manga, MangaStatus};
use super::{LongString, SortOrder};
use async_graphql::InputObject;
use std::cmp::Ordering;

macro_rules! filter {
    ($name:ident, $t:ty) => {
        #[derive(InputObject, Default)]
        pub(super) struct $name {
            is_null: Option<bool>,
            equal_to: Option<$t>,
            not_equal_to: Option<$t>,
            not_equal_to_all: Option<Vec<$t>>,
            not_equal_to_any: Option<Vec<$t>>,
            distinct_from: Option<$t>,
            distinct_from_all: Option<Vec<$t>>,
            distinct_from_any: Option<Vec<$t>>,
            not_distinct_from: Option<$t>,
            #[graphql(name = "in")]
            one_of: Option<Vec<$t>>,
            not_in: Option<Vec<$t>>,
            less_than: Option<$t>,
            less_than_or_equal_to: Option<$t>,
            greater_than: Option<$t>,
            greater_than_or_equal_to: Option<$t>,
        }

        impl $name {
            pub(super) fn ok(&self, v: Option<$t>) -> bool {
                let is = |o: &Option<$t>, f: fn(&$t, &$t) -> bool| o.as_ref().is_none_or(|x| v.as_ref().is_some_and(|v| f(v, x)));
                let apart = |x: &$t| v.as_ref() != Some(x);
                let differs = |x: &$t| v.as_ref().is_some_and(|v| v != x);
                self.is_null.is_none_or(|n| n == v.is_none())
                    && is(&self.equal_to, |v, x| v == x)
                    && is(&self.not_equal_to, |v, x| v != x)
                    && self.not_equal_to_all.as_ref().is_none_or(|l| l.iter().all(differs))
                    && self.not_equal_to_any.as_ref().is_none_or(|l| l.iter().any(differs))
                    && self.distinct_from.as_ref().is_none_or(apart)
                    && self.distinct_from_all.as_ref().is_none_or(|l| l.iter().all(apart))
                    && self.distinct_from_any.as_ref().is_none_or(|l| l.iter().any(apart))
                    && self.not_distinct_from.as_ref().is_none_or(|x| !apart(x))
                    && self.one_of.as_ref().is_none_or(|l| v.as_ref().is_some_and(|v| l.contains(v)))
                    && self.not_in.as_ref().is_none_or(|l| v.as_ref().is_some_and(|v| !l.contains(v)))
                    && is(&self.less_than, |v, x| v < x)
                    && is(&self.less_than_or_equal_to, |v, x| v <= x)
                    && is(&self.greater_than, |v, x| v > x)
                    && is(&self.greater_than_or_equal_to, |v, x| v >= x)
            }
        }
    };
}

pub(super) use filter;

filter!(BooleanFilterInput, bool);
filter!(IntFilterInput, i64);
filter!(LongFilterInput, LongString);
filter!(DoubleFilterInput, f64);
filter!(MangaStatusFilterInput, MangaStatus);

/// SQL's LIKE: `%` is any text, `_` any one character.
fn like(text: &str, pattern: &str) -> bool {
    let (t, p): (Vec<char>, Vec<char>) = (text.chars().collect(), pattern.chars().collect());
    let (mut i, mut j, mut back) = (0, 0, None);
    while i < t.len() {
        match p.get(j) {
            Some('%') => {
                back = Some((j, i));
                j += 1;
            }
            Some(c) if *c == '_' || *c == t[i] => (i, j) = (i + 1, j + 1),
            _ => match back {
                // The last % takes one character more.
                Some((at, from)) => {
                    back = Some((at, from + 1));
                    (i, j) = (from + 1, at + 1);
                }
                None => return false,
            },
        }
    }
    p[j..].iter().all(|c| *c == '%')
}

/// Every comparison of text comes alone, for all of a list, and for any of it.
macro_rules! text_filter {
    ($($one:ident $all:ident $any:ident $fold:literal $f:expr;)*) => {
        #[derive(InputObject, Default)]
        pub(super) struct StringFilterInput {
            is_null: Option<bool>,
            equal_to: Option<String>,
            distinct_from: Option<String>,
            distinct_from_all: Option<Vec<String>>,
            distinct_from_any: Option<Vec<String>>,
            distinct_from_insensitive: Option<String>,
            distinct_from_insensitive_all: Option<Vec<String>>,
            distinct_from_insensitive_any: Option<Vec<String>>,
            not_distinct_from: Option<String>,
            not_distinct_from_insensitive: Option<String>,
            #[graphql(name = "in")]
            one_of: Option<Vec<String>>,
            in_insensitive: Option<Vec<String>>,
            not_in: Option<Vec<String>>,
            not_in_insensitive: Option<Vec<String>>,
            less_than: Option<String>,
            less_than_insensitive: Option<String>,
            less_than_or_equal_to: Option<String>,
            less_than_or_equal_to_insensitive: Option<String>,
            greater_than: Option<String>,
            greater_than_insensitive: Option<String>,
            greater_than_or_equal_to: Option<String>,
            greater_than_or_equal_to_insensitive: Option<String>,
            $($one: Option<String>, $all: Option<Vec<String>>, $any: Option<Vec<String>>,)*
        }

        impl StringFilterInput {
            pub(super) fn ok(&self, v: Option<&str>) -> bool {
                let low = v.map(str::to_lowercase);
                let test = |x: &String, fold: bool, f: fn(&str, &str) -> bool| match (&low, v) {
                    (Some(low), _) if fold => f(low, &x.to_lowercase()),
                    (_, Some(v)) => f(v, x),
                    _ => false,
                };
                let is = |o: &Option<String>, fold: bool, f: fn(&str, &str) -> bool| o.as_ref().is_none_or(|x| test(x, fold, f));
                let apart = |x: &String| v != Some(x.as_str());
                let apart_low = |x: &String| low.as_ref() != Some(&x.to_lowercase());
                let among = |l: &Option<Vec<String>>, fold: bool, want: bool| {
                    l.as_ref().is_none_or(|l| v.is_some() && l.iter().any(|x| test(x, fold, |v, x| v == x)) == want)
                };
                self.is_null.is_none_or(|n| n == v.is_none())
                    && is(&self.equal_to, false, |v, x| v == x)
                    && self.distinct_from.as_ref().is_none_or(apart)
                    && self.distinct_from_all.as_ref().is_none_or(|l| l.iter().all(apart))
                    && self.distinct_from_any.as_ref().is_none_or(|l| l.iter().any(apart))
                    && self.distinct_from_insensitive.as_ref().is_none_or(apart_low)
                    && self.distinct_from_insensitive_all.as_ref().is_none_or(|l| l.iter().all(apart_low))
                    && self.distinct_from_insensitive_any.as_ref().is_none_or(|l| l.iter().any(apart_low))
                    && self.not_distinct_from.as_ref().is_none_or(|x| !apart(x))
                    && self.not_distinct_from_insensitive.as_ref().is_none_or(|x| !apart_low(x))
                    && among(&self.one_of, false, true)
                    && among(&self.in_insensitive, true, true)
                    && among(&self.not_in, false, false)
                    && among(&self.not_in_insensitive, true, false)
                    && is(&self.less_than, false, |v, x| v < x)
                    && is(&self.less_than_insensitive, true, |v, x| v < x)
                    && is(&self.less_than_or_equal_to, false, |v, x| v <= x)
                    && is(&self.less_than_or_equal_to_insensitive, true, |v, x| v <= x)
                    && is(&self.greater_than, false, |v, x| v > x)
                    && is(&self.greater_than_insensitive, true, |v, x| v > x)
                    && is(&self.greater_than_or_equal_to, false, |v, x| v >= x)
                    && is(&self.greater_than_or_equal_to_insensitive, true, |v, x| v >= x)
                    $(
                        && is(&self.$one, $fold, $f)
                        && self.$all.as_ref().is_none_or(|l| l.iter().all(|x| test(x, $fold, $f)))
                        && self.$any.as_ref().is_none_or(|l| l.iter().any(|x| test(x, $fold, $f)))
                    )*
            }
        }
    };
}

text_filter! {
    not_equal_to not_equal_to_all not_equal_to_any false |v, x| v != x;
    includes includes_all includes_any false |v, x| v.contains(x);
    includes_insensitive includes_insensitive_all includes_insensitive_any true |v, x| v.contains(x);
    not_includes not_includes_all not_includes_any false |v, x| !v.contains(x);
    not_includes_insensitive not_includes_insensitive_all not_includes_insensitive_any true |v, x| !v.contains(x);
    starts_with starts_with_all starts_with_any false |v, x| v.starts_with(x);
    starts_with_insensitive starts_with_insensitive_all starts_with_insensitive_any true |v, x| v.starts_with(x);
    not_starts_with not_starts_with_all not_starts_with_any false |v, x| !v.starts_with(x);
    not_starts_with_insensitive not_starts_with_insensitive_all not_starts_with_insensitive_any true |v, x| !v.starts_with(x);
    ends_with ends_with_all ends_with_any false |v, x| v.ends_with(x);
    ends_with_insensitive ends_with_insensitive_all ends_with_insensitive_any true |v, x| v.ends_with(x);
    not_ends_with not_ends_with_all not_ends_with_any false |v, x| !v.ends_with(x);
    not_ends_with_insensitive not_ends_with_insensitive_all not_ends_with_insensitive_any true |v, x| !v.ends_with(x);
    like like_all like_any false |v, x| like(v, x);
    like_insensitive like_insensitive_all like_insensitive_any true |v, x| like(v, x);
    not_like not_like_all not_like_any false |v, x| !like(v, x);
    not_like_insensitive not_like_insensitive_all not_like_insensitive_any true |v, x| !like(v, x);
}

/// Several fields, all of which must hold, and other filters of the same kind joined by `and`, `or` and `not`.
macro_rules! filters {
    ($name:ident for $of:ty { $($f:ident: $t:ty => $get:expr;)* }) => {
        #[derive(InputObject, Default)]
        pub(super) struct $name {
            // Boxed: these nest, and every level of them would be some kilobytes of stack.
            $($f: Option<Box<$t>>,)*
            and: Option<Vec<$name>>,
            or: Option<Vec<$name>>,
            not: Option<Box<$name>>,
        }

        impl $name {
            pub(super) fn ok(&self, v: &$of) -> bool {
                $(self.$f.as_ref().is_none_or(|f| { let test: fn(&$t, &$of) -> bool = $get; test(f, v) }) &&)*
                self.and.as_ref().is_none_or(|l| l.iter().all(|f| f.ok(v)))
                    && self.or.as_ref().is_none_or(|l| l.iter().any(|f| f.ok(v)))
                    && self.not.as_ref().is_none_or(|f| !f.ok(v))
            }
        }
    };
}
pub(super) use filters;

/// Fields that must be equal to what is given.
macro_rules! condition {
    ($name:ident for $of:ty { $($f:ident: $t:ty => $get:expr;)* }) => {
        #[derive(InputObject, Default)]
        pub(super) struct $name {
            $(pub(super) $f: Option<$t>,)*
        }

        impl $name {
            pub(super) fn ok(&self, v: &$of) -> bool {
                $(self.$f.as_ref().is_none_or(|x| { let test: fn(&$t, &$of) -> bool = $get; test(x, v) }) &&)* true
            }
        }
    };
}
pub(super) use condition;

fn long(v: Option<i64>) -> Option<LongString> {
    v.map(LongString)
}

fn text(v: &Option<String>) -> Option<&str> {
    v.as_deref()
}

filters!(MangaFilterInput for Manga {
    id: IntFilterInput => |f, m| f.ok(Some(m.row.id));
    source_id: LongFilterInput => |f, m| f.ok(Some(LongString(m.row.source)));
    url: StringFilterInput => |f, m| f.ok(Some(&m.row.url));
    real_url: StringFilterInput => |f, m| f.ok(text(&m.real));
    title: StringFilterInput => |f, m| f.ok(Some(&m.row.title));
    thumbnail_url: StringFilterInput => |f, m| f.ok(Some(&m.thumbnail()));
    initialized: BooleanFilterInput => |f, m| f.ok(Some(m.known()));
    artist: StringFilterInput => |f, m| f.ok(text(&m.row.artist));
    author: StringFilterInput => |f, m| f.ok(text(&m.row.author));
    description: StringFilterInput => |f, m| f.ok(text(&m.row.description));
    genre: StringFilterInput => |f, m| f.ok(Some(&m.row.genres.join(", ")));
    status: MangaStatusFilterInput => |f, m| f.ok(Some(MangaStatus::of(&m.row.status)));
    in_library: BooleanFilterInput => |f, m| f.ok(Some(m.row.in_library));
    in_library_at: LongFilterInput => |f, m| f.ok(long(Some(m.row.added_at.unwrap_or(0))));
    last_fetched_at: LongFilterInput => |f, m| f.ok(long(m.row.checked_at));
    chapters_last_fetched_at: LongFilterInput => |f, m| f.ok(long(m.row.checked_at));
    category_id: IntFilterInput => |f, m| m.category_ids().iter().any(|c| f.ok(Some(*c)));
});

condition!(MangaConditionInput for Manga {
    id: i64 => |x, m| *x == m.row.id;
    source_id: LongString => |x, m| x.0 == m.row.source;
    url: String => |x, m| *x == m.row.url;
    real_url: String => |x, m| m.real.as_ref() == Some(x);
    title: String => |x, m| *x == m.row.title;
    thumbnail_url: String => |x, m| *x == m.thumbnail();
    initialized: bool => |x, m| *x == m.known();
    artist: String => |x, m| m.row.artist.as_ref() == Some(x);
    author: String => |x, m| m.row.author.as_ref() == Some(x);
    description: String => |x, m| m.row.description.as_ref() == Some(x);
    genre: Vec<String> => |x, m| x.iter().all(|g| m.row.genres.iter().any(|h| h.eq_ignore_ascii_case(g)));
    status: MangaStatus => |x, m| *x == MangaStatus::of(&m.row.status);
    in_library: bool => |x, m| *x == m.row.in_library;
    in_library_at: LongString => |x, m| x.0 == m.row.added_at.unwrap_or(0);
    last_fetched_at: LongString => |x, m| m.row.checked_at == Some(x.0);
    chapters_last_fetched_at: LongString => |x, m| m.row.checked_at == Some(x.0);
    category_ids: Vec<i64> => |x, m| m.category_ids().iter().any(|c| x.contains(c));
});

filters!(ChapterFilterInput for Chapter {
    id: IntFilterInput => |f, c| f.ok(Some(c.row.id));
    url: StringFilterInput => |f, c| f.ok(Some(&c.row.url));
    real_url: StringFilterInput => |f, c| f.ok(text(&c.real));
    name: StringFilterInput => |f, c| f.ok(Some(&c.row.name));
    upload_date: LongFilterInput => |f, c| f.ok(Some(c.uploaded()));
    chapter_number: DoubleFilterInput => |f, c| f.ok(Some(c.number()));
    scanlator: StringFilterInput => |f, c| f.ok(text(&c.row.scanlator));
    manga_id: IntFilterInput => |f, c| f.ok(Some(c.series));
    is_read: BooleanFilterInput => |f, c| f.ok(Some(c.row.read));
    is_bookmarked: BooleanFilterInput => |f, c| f.ok(Some(c.row.bookmarked));
    last_page_read: IntFilterInput => |f, c| f.ok(Some(c.row.last_page));
    last_read_at: LongFilterInput => |f, c| f.ok(long(Some(c.row.last_read_at.unwrap_or(0))));
    source_order: IntFilterInput => |f, c| f.ok(Some(c.place));
    fetched_at: LongFilterInput => |f, c| f.ok(long(Some(c.row.fetched_at)));
    is_downloaded: BooleanFilterInput => |f, c| f.ok(Some(c.row.downloaded));
    page_count: IntFilterInput => |f, c| f.ok(Some(c.row.page_count.unwrap_or(-1)));
    in_library: BooleanFilterInput => |f, c| f.ok(Some(c.in_library));
});

condition!(ChapterConditionInput for Chapter {
    id: i64 => |x, c| *x == c.row.id;
    url: String => |x, c| *x == c.row.url;
    real_url: String => |x, c| c.real.as_ref() == Some(x);
    name: String => |x, c| *x == c.row.name;
    upload_date: LongString => |x, c| *x == c.uploaded();
    chapter_number: f64 => |x, c| *x == c.number();
    scanlator: String => |x, c| c.row.scanlator.as_ref() == Some(x);
    manga_id: i64 => |x, c| *x == c.series;
    is_read: bool => |x, c| *x == c.row.read;
    is_bookmarked: bool => |x, c| *x == c.row.bookmarked;
    last_page_read: i64 => |x, c| *x == c.row.last_page;
    last_read_at: LongString => |x, c| x.0 == c.row.last_read_at.unwrap_or(0);
    source_order: i64 => |x, c| *x == c.place;
    fetched_at: LongString => |x, c| x.0 == c.row.fetched_at;
    is_downloaded: bool => |x, c| *x == c.row.downloaded;
    page_count: i64 => |x, c| *x == c.row.page_count.unwrap_or(-1);
});

filters!(CategoryFilterInput for Category {
    id: IntFilterInput => |f, c| f.ok(Some(c.id));
    name: StringFilterInput => |f, c| f.ok(Some(&c.name));
    order: IntFilterInput => |f, c| f.ok(Some(c.order));
    default: BooleanFilterInput => |f, c| f.ok(Some(c.id == 0));
});

condition!(CategoryConditionInput for Category {
    id: i64 => |x, c| *x == c.id;
    name: String => |x, c| *x == c.name;
    order: i64 => |x, c| *x == c.order;
    default: bool => |x, c| *x == (c.id == 0);
});

/// What to sort by: an enum, the input that names it with a direction, and how two things compare by it.
macro_rules! order {
    ($by:ident, $input:ident for $of:ty { $($v:ident => $cmp:expr;)* }) => {
        #[derive(Clone, Copy, PartialEq, Eq, async_graphql::Enum)]
        pub(super) enum $by { $($v,)* }

        #[derive(async_graphql::InputObject, Clone, Copy)]
        pub(super) struct $input {
            by: $by,
            by_type: Option<SortOrder>,
        }

        impl $by {
            fn cmp(self, a: &$of, b: &$of) -> Ordering {
                match self { $($by::$v => { let cmp: fn(&$of, &$of) -> Ordering = $cmp; cmp(a, b) })* }
            }

            /// Sorts by the first, ties by the next, and so on. `by` and `by_type` are the old way of asking for one.
            pub(super) fn sort(list: &mut [$of], order: Option<Vec<$input>>, by: Option<$by>, by_type: Option<SortOrder>) {
                let mut all = order.unwrap_or_default();
                all.extend(by.map(|by| $input { by, by_type }));
                // The last is sorted by first: the sort keeps ties as they were.
                for o in all.iter().rev() {
                    list.sort_by(|a, b| {
                        let by = o.by.cmp(a, b);
                        if o.by_type.is_some_and(SortOrder::down) { by.reverse() } else { by }
                    });
                }
            }
        }
    };
}
pub(super) use order;

fn fold(a: &str, b: &str) -> Ordering {
    a.to_lowercase().cmp(&b.to_lowercase())
}

order!(MangaOrderBy, MangaOrderInput for Manga {
    Id => |a, b| a.row.id.cmp(&b.row.id);
    Title => |a, b| fold(&a.row.title, &b.row.title);
    InLibraryAt => |a, b| a.row.added_at.cmp(&b.row.added_at);
    LastFetchedAt => |a, b| a.row.checked_at.cmp(&b.row.checked_at);
});

order!(ChapterOrderBy, ChapterOrderInput for Chapter {
    Id => |a, b| a.row.id.cmp(&b.row.id);
    SourceOrder => |a, b| a.place.cmp(&b.place);
    Name => |a, b| a.row.name.cmp(&b.row.name);
    UploadDate => |a, b| a.row.uploaded_at.cmp(&b.row.uploaded_at);
    ChapterNumber => |a, b| a.number().total_cmp(&b.number());
    LastReadAt => |a, b| a.row.last_read_at.cmp(&b.row.last_read_at);
    FetchedAt => |a, b| a.row.fetched_at.cmp(&b.row.fetched_at);
});

order!(CategoryOrderBy, CategoryOrderInput for Category {
    Id => |a, b| a.id.cmp(&b.id);
    Name => |a, b| fold(&a.name, &b.name);
    Order => |a, b| a.order.cmp(&b.order);
});

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comparisons_of_text() {
        assert!(like("One Piece", "One%") && like("One Piece", "%Pi_ce") && like("abc", "%") && like("aXbXc", "%X%c"));
        assert!(!like("One Piece", "one%") && !like("abc", "ab") && !like("", "_") && like("", "%"));
        let f = StringFilterInput { includes_insensitive_any: Some(vec!["PIE".into(), "zzz".into()]), ..Default::default() };
        assert!(f.ok(Some("One Piece")) && !f.ok(Some("Two")) && !f.ok(None));
        let f = StringFilterInput { distinct_from: Some("a".into()), ..Default::default() };
        assert!(f.ok(None) && f.ok(Some("b")) && !f.ok(Some("a")));
        let f = IntFilterInput { greater_than: Some(0), one_of: Some(vec![1, 2, -1]), ..Default::default() };
        assert!(f.ok(Some(2)) && !f.ok(Some(-1)) && !f.ok(Some(3)) && !f.ok(None));
    }
}
