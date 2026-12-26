//! Extensions, their repositories ("stores"), sources, a source's search filters and its own settings.

use super::filter::{BooleanFilterInput, IntFilterInput, LongFilterInput, StringFilterInput, condition, filters, order};
use super::library::{Manga, mangas};
use super::meta::{SourceMeta, metas};
use super::{Cursor, Gql, Here, LongString, NodeList, Paging, SortOrder, inputs, payloads, refused, state};
use crate::api::{not_found, with_store};
use crate::sources::{self as own, RepoSummary};
use async_graphql::{Context, Enum, InputObject, Object, SimpleObject, Union, Upload};
use axum::Json;
use axum::extract::{Path, State};
use serde_json::{Value, json};
use std::cmp::Ordering;
use std::sync::Arc;
use tankobon_store::{LOCAL, SeriesWant, SourceRow};

/// In Suwayomi's words, which its clients recognise.
pub(super) fn not_installed(source: i64) -> async_graphql::Error {
    async_graphql::Error::new(format!("Source not installed: {source}"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Enum)]
pub(super) enum ContentWarning {
    Safe,
    Mixed,
    Nsfw,
}

super::filter::filter!(ContentWarningFilterInput, ContentWarning);

// ---- Extensions

#[derive(Clone, Default)]
pub(super) struct Extension {
    pkg: String,
    name: String,
    lang: String,
    lib: String,
    version_code: i64,
    version_name: String,
    nsfw: bool,
    mixed: bool,
    installed: bool,
    update: bool,
    obsolete: bool,
    repo: Option<String>,
    apk: Option<String>,
    jar: Option<String>,
}

impl Extension {
    fn warning(&self) -> ContentWarning {
        match (self.nsfw, self.mixed) {
            (true, _) => ContentWarning::Nsfw,
            (_, true) => ContentWarning::Mixed,
            _ => ContentWarning::Safe,
        }
    }

    fn icon(&self) -> String {
        format!("/api/extensions/{}/icon", self.pkg)
    }

    fn apk_file(&self) -> Option<&str> {
        self.apk.as_deref().and_then(|u| u.rsplit('/').next())
    }

    /// What stands for the library folder's own: Suwayomi has one, and a source cannot be without.
    fn local() -> Self {
        Extension {
            pkg: "local".into(),
            name: "Local source".into(),
            lang: "localsourcelang".into(),
            installed: true,
            ..Default::default()
        }
    }
}

/// Installed extensions first, then what the repositories offer besides.
async fn extensions(st: &Here, refresh: bool) -> Gql<Vec<Extension>> {
    let (have, sources) = with_store(st, |s| Ok((s.extensions()?, s.sources()?))).await?;
    let c = own::catalog(st, refresh).await?;
    let lang = |all: &mut dyn Iterator<Item = &str>| {
        let set: std::collections::BTreeSet<&str> = all.collect();
        if set.len() == 1 { set.first().map_or("all", |l| *l).to_owned() } else { "all".to_owned() }
    };
    let mut out: Vec<Extension> = have
        .iter()
        .map(|e| {
            let offered = c.available.iter().find(|(_, a)| a.pkg == e.pkg).map(|(_, a)| a);
            // Gone from a repository that did answer.
            let answered = c.repos.iter().any(|r| r.error.is_none() && Some(&r.url) == e.repo.as_ref());
            Extension {
                pkg: e.pkg.clone(),
                name: e.name.clone(),
                lang: lang(&mut sources.iter().filter(|s| s.pkg == e.pkg).map(|s| s.lang.as_str())),
                lib: e.lib.to_string(),
                version_code: e.version_code,
                version_name: e.version_name.clone(),
                nsfw: e.nsfw,
                mixed: offered.is_some_and(|a| a.content_warning == 2),
                installed: true,
                update: offered.is_some_and(|a| a.version_code > e.version_code),
                obsolete: offered.is_none() && answered,
                repo: e.repo.clone(),
                apk: offered.map(|a| a.apk_url.clone()),
                jar: offered.and_then(|a| a.jar_url.clone()),
            }
        })
        .collect();
    out.extend(c.available.iter().filter(|(_, a)| !have.iter().any(|e| e.pkg == a.pkg)).map(|(repo, a)| Extension {
        pkg: a.pkg.clone(),
        name: a.name.clone(),
        lang: lang(&mut a.sources.iter().map(|s| s.lang.as_str())),
        lib: a.lib_version.clone(),
        version_code: a.version_code,
        version_name: a.version_name.clone(),
        nsfw: a.nsfw(),
        mixed: a.content_warning == 2,
        repo: Some(repo.clone()),
        apk: Some(a.apk_url.clone()),
        jar: a.jar_url.clone(),
        ..Default::default()
    }));
    Ok(out)
}

async fn extension(st: &Here, pkg: &str) -> Gql<Extension> {
    extensions(st, false).await?.into_iter().find(|e| e.pkg == pkg).ok_or_else(|| not_found("extension").into())
}

#[Object(name = "ExtensionType")]
impl Extension {
    async fn pkg_name(&self) -> &str {
        &self.pkg
    }
    async fn name(&self) -> &str {
        &self.name
    }
    async fn lang(&self) -> &str {
        &self.lang
    }
    async fn apk_name(&self) -> Option<&str> {
        self.apk_file()
    }
    async fn apk_url(&self) -> Option<&str> {
        self.apk.as_deref()
    }
    async fn jar_url(&self) -> Option<&str> {
        self.jar.as_deref()
    }
    async fn extension_lib(&self) -> Option<&str> {
        Some(self.lib.as_str()).filter(|l| !l.is_empty())
    }
    async fn version_code(&self) -> i64 {
        self.version_code
    }
    async fn version_code_long(&self) -> LongString {
        LongString(self.version_code)
    }
    async fn version_name(&self) -> &str {
        &self.version_name
    }
    async fn icon_url(&self) -> String {
        self.icon()
    }
    async fn content_warning(&self) -> ContentWarning {
        self.warning()
    }
    async fn is_nsfw(&self) -> bool {
        self.nsfw
    }
    async fn is_installed(&self) -> bool {
        self.installed
    }
    async fn is_obsolete(&self) -> bool {
        self.obsolete
    }
    async fn has_update(&self) -> bool {
        self.update
    }
    async fn repo(&self) -> Option<&str> {
        self.repo.as_deref()
    }
    async fn store_index_url(&self) -> Option<&str> {
        self.repo.as_deref()
    }
    async fn extension_store(&self, ctx: &Context<'_>) -> Gql<Option<ExtensionStore>> {
        let all = stores(state(ctx)?).await?;
        Ok(all.into_iter().find(|s| Some(&s.0.url) == self.repo.as_ref()))
    }
    async fn source(&self, ctx: &Context<'_>) -> Gql<NodeList<Source>> {
        let rows = with_store(state(ctx)?, |s| s.sources()).await?;
        let of = rows.into_iter().filter(|r| r.pkg == self.pkg).map(|r| Source { id: r.id, row: Some(Arc::new(r)) });
        Ok(NodeList::all(of.collect()))
    }
}

// ---- Repositories

#[derive(Clone)]
pub(super) struct ExtensionStore(RepoSummary);

impl ExtensionStore {
    fn title(&self) -> &str {
        self.0.name.as_deref().filter(|n| !n.is_empty()).unwrap_or(&self.0.url)
    }

    /// Stores have no number here: their place in the list.
    fn id(&self) -> i64 {
        0
    }
}

async fn stores(st: &Here) -> Gql<Vec<ExtensionStore>> {
    Ok(own::catalog(st, false).await?.repos.into_iter().map(ExtensionStore).collect())
}

#[Object(name = "ExtensionStoreType")]
impl ExtensionStore {
    async fn index_url(&self) -> &str {
        &self.0.url
    }
    async fn name(&self) -> &str {
        self.title()
    }
    async fn badge_label(&self) -> &str {
        &self.0.about.badge_label
    }
    async fn signing_key(&self) -> &str {
        &self.0.about.signing_key
    }
    async fn contact_website(&self) -> &str {
        &self.0.about.website
    }
    async fn contact_discord(&self) -> Option<&str> {
        None
    }
    async fn extension_list_url(&self) -> Option<&str> {
        self.0.about.extension_list_url.as_deref()
    }
    async fn is_legacy(&self) -> bool {
        false
    }
    async fn extensions(&self, ctx: &Context<'_>) -> Gql<NodeList<Extension>> {
        let all = extensions(state(ctx)?, false).await?;
        Ok(NodeList::all(all.into_iter().filter(|e| e.repo.as_ref() == Some(&self.0.url)).collect()))
    }
}

// ---- Sources

#[derive(Clone)]
pub(super) struct Source {
    id: i64,
    /// None: the library folder, or a source whose extension is gone.
    row: Option<Arc<SourceRow>>,
}

impl Source {
    pub(super) async fn find(st: &Here, id: i64) -> Gql<Self> {
        Ok(Source { id, row: with_store(st, move |s| s.source(id)).await?.map(Arc::new) })
    }

    fn label(&self) -> String {
        match &self.row {
            Some(r) if r.lang.is_empty() || r.lang == "all" => r.name.clone(),
            Some(r) => format!("{} ({})", r.name, r.lang.to_uppercase()),
            None if self.id == LOCAL => "Local source".into(),
            None => self.id.to_string(),
        }
    }

    fn title(&self) -> String {
        self.row.as_ref().map_or_else(|| self.label(), |r| r.name.clone())
    }

    fn language(&self) -> &str {
        self.row.as_ref().map_or("localsourcelang", |r| &r.lang)
    }

    fn nsfw(&self) -> bool {
        self.row.as_ref().is_some_and(|r| r.nsfw)
    }

    fn warning(&self) -> ContentWarning {
        if self.nsfw() { ContentWarning::Nsfw } else { ContentWarning::Safe }
    }

    /// Asks the extension helper something about this source.
    async fn ask(&self, st: &Here, method: &str, more: Value) -> Gql<Value> {
        let (_, ext) = own::source(st, self.id).await?;
        let mut params = json!({ "ext": ext, "source": self.id });
        if let (Some(p), Value::Object(more)) = (params.as_object_mut(), more) {
            p.extend(more);
        }
        Ok(st.bridge.call_value(method, params).await.map_err(crate::api::ApiError::from)?)
    }

    async fn settings(&self, st: &Here) -> Gql<Vec<Preference>> {
        if !self.row.as_ref().is_some_and(|r| r.configurable) {
            return Ok(Vec::new());
        }
        Ok(preferences(&self.ask(st, "preferences", json!({})).await?))
    }
}

#[Object(name = "SourceType")]
impl Source {
    async fn id(&self) -> LongString {
        LongString(self.id)
    }
    async fn name(&self) -> String {
        self.title()
    }
    async fn lang(&self) -> &str {
        self.language()
    }
    async fn display_name(&self) -> String {
        self.label()
    }
    async fn icon_url(&self) -> String {
        self.row.as_ref().map(|r| format!("/api/extensions/{}/icon", r.pkg)).unwrap_or_default()
    }
    async fn base_url(&self) -> Option<&str> {
        self.row.as_ref().and_then(|r| r.base_url.as_deref())
    }
    async fn home_url(&self) -> Option<&str> {
        self.row.as_ref().and_then(|r| r.base_url.as_deref())
    }
    async fn content_warning(&self) -> ContentWarning {
        self.warning()
    }
    async fn is_nsfw(&self) -> bool {
        self.nsfw()
    }
    async fn is_configurable(&self) -> bool {
        self.row.as_ref().is_some_and(|r| r.configurable)
    }
    async fn supports_latest(&self) -> bool {
        self.row.as_ref().is_some_and(|r| r.supports_latest)
    }
    async fn extension(&self, ctx: &Context<'_>) -> Gql<Extension> {
        match &self.row {
            Some(r) => extension(state(ctx)?, &r.pkg).await,
            None => Ok(Extension::local()),
        }
    }
    async fn filters(&self, ctx: &Context<'_>) -> Gql<Vec<Filter>> {
        if self.row.is_none() {
            return Ok(Vec::new());
        }
        let Json(list) = own::filters(State(state(ctx)?.app.clone()), Path(self.id)).await?;
        Ok(filters(&list))
    }
    async fn preferences(&self, ctx: &Context<'_>) -> Gql<Vec<Preference>> {
        self.settings(state(ctx)?).await
    }
    async fn manga(&self, ctx: &Context<'_>) -> Gql<NodeList<Manga>> {
        Ok(NodeList::all(mangas(state(ctx)?, SeriesWant { source: Some(self.id), ..Default::default() }).await?))
    }
    async fn meta(&self, ctx: &Context<'_>) -> Gql<Vec<SourceMeta>> {
        metas(state(ctx)?, LongString(self.id)).await
    }
}

pub(super) async fn source(st: &Here, id: LongString) -> Gql<Source> {
    let s = Source::find(st, id.0).await?;
    if s.row.is_none() && id.0 != LOCAL { Err(not_installed(id.0)) } else { Ok(s) }
}

// ---- Search filters

#[derive(Clone, Copy, PartialEq, Eq, Enum)]
enum TriState {
    Ignore,
    Include,
    Exclude,
}

#[derive(SimpleObject)]
struct HeaderFilter {
    name: String,
}
#[derive(SimpleObject)]
struct SeparatorFilter {
    name: String,
}
#[derive(SimpleObject)]
struct SelectFilter {
    name: String,
    values: Vec<String>,
    default: i64,
}
#[derive(SimpleObject)]
struct TextFilter {
    name: String,
    default: String,
}
#[derive(SimpleObject)]
struct CheckBoxFilter {
    name: String,
    default: bool,
}
#[derive(SimpleObject)]
struct TriStateFilter {
    name: String,
    default: TriState,
}
#[derive(SimpleObject)]
struct SortSelection {
    index: i64,
    ascending: bool,
}
#[derive(SimpleObject)]
struct SortFilter {
    name: String,
    values: Vec<String>,
    default: Option<SortSelection>,
}
#[derive(SimpleObject)]
struct GroupFilter {
    name: String,
    filters: Vec<Filter>,
}

#[derive(Union)]
enum Filter {
    Header(HeaderFilter),
    Separator(SeparatorFilter),
    Select(SelectFilter),
    Text(TextFilter),
    CheckBox(CheckBoxFilter),
    TriState(TriStateFilter),
    Sort(SortFilter),
    Group(GroupFilter),
}

fn words(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().map(|x| x.as_str().map_or_else(|| x.to_string(), str::to_owned)).collect()
}

/// The helper's filter list (docs/BRIDGE.md) in Suwayomi's types.
fn filters(list: &Value) -> Vec<Filter> {
    let one = |f: &Value| {
        let (name, state) = (f["name"].as_str().unwrap_or_default().to_owned(), &f["state"]);
        match f["type"].as_str().unwrap_or_default() {
            "separator" => Filter::Separator(SeparatorFilter { name }),
            "select" => Filter::Select(SelectFilter { name, values: words(&f["values"]), default: state.as_i64().unwrap_or(0) }),
            "text" => Filter::Text(TextFilter { name, default: state.as_str().unwrap_or_default().to_owned() }),
            "checkbox" => Filter::CheckBox(CheckBoxFilter { name, default: state.as_bool().unwrap_or(false) }),
            "tristate" => {
                let default = match state.as_i64() {
                    Some(1) => TriState::Include,
                    Some(2) => TriState::Exclude,
                    _ => TriState::Ignore,
                };
                Filter::TriState(TriStateFilter { name, default })
            }
            "sort" => {
                let default = state["index"].as_i64().map(|index| SortSelection { index, ascending: state["ascending"] == true });
                Filter::Sort(SortFilter { name, values: words(&f["values"]), default })
            }
            "group" => Filter::Group(GroupFilter { name, filters: filters(state) }),
            _ => Filter::Header(HeaderFilter { name }),
        }
    };
    list.as_array().into_iter().flatten().map(one).collect()
}

#[derive(InputObject)]
struct SortSelectionInput {
    index: i64,
    ascending: bool,
}

#[derive(InputObject)]
pub(super) struct FilterChangeInput {
    position: i64,
    select_state: Option<i64>,
    text_state: Option<String>,
    check_box_state: Option<bool>,
    tri_state: Option<TriState>,
    sort_state: Option<SortSelectionInput>,
    group_change: Option<Box<FilterChangeInput>>,
}

impl FilterChangeInput {
    /// As the helper takes a change.
    pub(super) fn change(&self) -> Value {
        let state = if let Some(n) = self.select_state {
            json!(n)
        } else if let Some(t) = &self.text_state {
            json!(t)
        } else if let Some(on) = self.check_box_state {
            json!(on)
        } else if let Some(t) = self.tri_state {
            json!(match t {
                TriState::Ignore => 0,
                TriState::Include => 1,
                TriState::Exclude => 2,
            })
        } else if let Some(s) = &self.sort_state {
            json!({ "index": s.index, "ascending": s.ascending })
        } else {
            json!(self.group_change.iter().map(|g| g.change()).collect::<Vec<_>>())
        };
        json!({ "index": self.position, "state": state })
    }
}

// ---- A source's own settings

macro_rules! preference {
    ($($name:ident { $($f:ident: $t:ty),* $(,)? })*) => {$(
        #[derive(SimpleObject)]
        struct $name {
            key: Option<String>,
            title: Option<String>,
            summary: Option<String>,
            enabled: bool,
            visible: bool,
            $($f: $t,)*
        }
    )*};
}

preference! {
    SwitchPreference { current_value: Option<bool>, default: bool }
    CheckBoxPreference { current_value: Option<bool>, default: bool }
    EditTextPreference {
        current_value: Option<String>,
        default: Option<String>,
        dialog_title: Option<String>,
        dialog_message: Option<String>,
        text: Option<String>,
    }
    ListPreference { current_value: Option<String>, default: Option<String>, entries: Vec<String>, entry_values: Vec<String> }
    MultiSelectListPreference {
        current_value: Option<Vec<String>>,
        default: Option<Vec<String>>,
        dialog_title: Option<String>,
        dialog_message: Option<String>,
        entries: Vec<String>,
        entry_values: Vec<String>,
    }
}

#[derive(Union)]
enum Preference {
    Switch(SwitchPreference),
    CheckBox(CheckBoxPreference),
    EditText(EditTextPreference),
    List(ListPreference),
    MultiSelect(MultiSelectListPreference),
}

fn preferences(list: &Value) -> Vec<Preference> {
    let one = |p: &Value| {
        let t = |k: &str| p[k].as_str().map(str::to_owned);
        let (key, title, summary) = (t("key"), t("title"), t("summary"));
        let (enabled, visible) = (p["enabled"] != false, p["visible"] != false);
        let (now, default) = (&p["value"], &p["default"]);
        let set = |v: &Value| v.is_array().then(|| words(v));
        match p["type"].as_str().unwrap_or_default() {
            "switch" => {
                let (current_value, default) = (now.as_bool(), default.as_bool().unwrap_or(false));
                Preference::Switch(SwitchPreference { key, title, summary, enabled, visible, current_value, default })
            }
            "checkbox" => {
                let (current_value, default) = (now.as_bool(), default.as_bool().unwrap_or(false));
                Preference::CheckBox(CheckBoxPreference { key, title, summary, enabled, visible, current_value, default })
            }
            "list" => Preference::List(ListPreference {
                key,
                title,
                summary,
                enabled,
                visible,
                current_value: t("value"),
                default: t("default"),
                entries: words(&p["entries"]),
                entry_values: words(&p["entry_values"]),
            }),
            "multi" => Preference::MultiSelect(MultiSelectListPreference {
                key,
                title,
                summary,
                enabled,
                visible,
                current_value: set(now),
                default: set(default),
                dialog_title: t("dialog_title"),
                dialog_message: t("dialog_message"),
                entries: words(&p["entries"]),
                entry_values: words(&p["entry_values"]),
            }),
            // A plain line of text has a place in the list too, which changes are counted by.
            _ => Preference::EditText(EditTextPreference {
                key,
                title,
                summary,
                enabled,
                visible,
                current_value: t("value"),
                default: t("default"),
                dialog_title: t("dialog_title"),
                dialog_message: t("dialog_message"),
                text: t("text"),
            }),
        }
    };
    list.as_array().into_iter().flatten().map(one).collect()
}

#[derive(InputObject)]
struct SourcePreferenceChangeInput {
    position: i64,
    switch_state: Option<bool>,
    check_box_state: Option<bool>,
    edit_text_state: Option<String>,
    list_state: Option<String>,
    multi_select_state: Option<Vec<String>>,
}

// ---- Conditions

filters!(ExtensionFilterInput for Extension {
    store_index_url: StringFilterInput => |f, e| f.ok(e.repo.as_deref());
    repo: StringFilterInput => |f, e| f.ok(e.repo.as_deref());
    apk_name: StringFilterInput => |f, e| f.ok(e.apk_file());
    apk_url: StringFilterInput => |f, e| f.ok(e.apk.as_deref());
    jar_url: StringFilterInput => |f, e| f.ok(e.jar.as_deref());
    icon_url: StringFilterInput => |f, e| f.ok(Some(&e.icon()));
    extension_lib: StringFilterInput => |f, e| f.ok(Some(&e.lib));
    name: StringFilterInput => |f, e| f.ok(Some(&e.name));
    pkg_name: StringFilterInput => |f, e| f.ok(Some(&e.pkg));
    version_name: StringFilterInput => |f, e| f.ok(Some(&e.version_name));
    version_code: IntFilterInput => |f, e| f.ok(Some(e.version_code));
    version_code_long: LongFilterInput => |f, e| f.ok(Some(LongString(e.version_code)));
    lang: StringFilterInput => |f, e| f.ok(Some(&e.lang));
    content_warning: ContentWarningFilterInput => |f, e| f.ok(Some(e.warning()));
    is_nsfw: BooleanFilterInput => |f, e| f.ok(Some(e.nsfw));
    is_installed: BooleanFilterInput => |f, e| f.ok(Some(e.installed));
    has_update: BooleanFilterInput => |f, e| f.ok(Some(e.update));
    is_obsolete: BooleanFilterInput => |f, e| f.ok(Some(e.obsolete));
});

condition!(ExtensionConditionInput for Extension {
    store_index_url: String => |x, e| e.repo.as_ref() == Some(x);
    repo: String => |x, e| e.repo.as_ref() == Some(x);
    apk_name: String => |x, e| e.apk_file() == Some(x);
    apk_url: String => |x, e| e.apk.as_ref() == Some(x);
    jar_url: String => |x, e| e.jar.as_ref() == Some(x);
    icon_url: String => |x, e| *x == e.icon();
    extension_lib: String => |x, e| *x == e.lib;
    name: String => |x, e| *x == e.name;
    pkg_name: String => |x, e| *x == e.pkg;
    version_name: String => |x, e| *x == e.version_name;
    version_code: i64 => |x, e| *x == e.version_code;
    version_code_long: LongString => |x, e| x.0 == e.version_code;
    lang: String => |x, e| *x == e.lang;
    content_warning: ContentWarning => |x, e| *x == e.warning();
    is_nsfw: bool => |x, e| *x == e.nsfw;
    is_installed: bool => |x, e| *x == e.installed;
    has_update: bool => |x, e| *x == e.update;
    is_obsolete: bool => |x, e| *x == e.obsolete;
});

filters!(ExtensionStoreFilterInput for ExtensionStore {
    id: IntFilterInput => |f, s| f.ok(Some(s.id()));
    index_url: StringFilterInput => |f, s| f.ok(Some(&s.0.url));
    name: StringFilterInput => |f, s| f.ok(Some(s.title()));
});

condition!(ExtensionStoreConditionInput for ExtensionStore {
    id: i64 => |x, s| *x == s.id();
    index_url: String => |x, s| *x == s.0.url;
    name: String => |x, s| x == s.title();
});

filters!(SourceFilterInput for Source {
    id: LongFilterInput => |f, s| f.ok(Some(LongString(s.id)));
    name: StringFilterInput => |f, s| f.ok(Some(&s.title()));
    lang: StringFilterInput => |f, s| f.ok(Some(s.language()));
    content_warning: ContentWarningFilterInput => |f, s| f.ok(Some(s.warning()));
    is_nsfw: BooleanFilterInput => |f, s| f.ok(Some(s.nsfw()));
});

condition!(SourceConditionInput for Source {
    id: LongString => |x, s| x.0 == s.id;
    name: String => |x, s| *x == s.title();
    lang: String => |x, s| x == s.language();
    content_warning: ContentWarning => |x, s| *x == s.warning();
    is_nsfw: bool => |x, s| *x == s.nsfw();
});

order!(ExtensionOrderBy, ExtensionOrderInput for Extension {
    PkgName => |a, b| a.pkg.cmp(&b.pkg);
    Name => |a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase());
    ApkName => |a, b| a.apk_file().cmp(&b.apk_file());
});

order!(ExtensionStoreOrderBy, ExtensionStoreOrderInput for ExtensionStore {
    Name => |a, b| a.title().cmp(b.title());
    IndexUrl => |a, b| a.0.url.cmp(&b.0.url);
});

order!(SourceOrderBy, SourceOrderInput for Source {
    Id => |a, b| a.id.cmp(&b.id);
    Name => |a, b| a.title().to_lowercase().cmp(&b.title().to_lowercase());
    Lang => |a, b| a.language().cmp(b.language());
});

// ---- Queries

#[derive(Default)]
pub(super) struct SourceQuery;

#[Object]
impl SourceQuery {
    async fn extension(&self, ctx: &Context<'_>, pkg_name: String) -> Gql<Extension> {
        extension(state(ctx)?, &pkg_name).await
    }

    #[allow(clippy::too_many_arguments)]
    async fn extensions(
        &self,
        ctx: &Context<'_>,
        condition: Option<ExtensionConditionInput>,
        filter: Option<ExtensionFilterInput>,
        order_by: Option<ExtensionOrderBy>,
        order_by_type: Option<SortOrder>,
        order: Option<Vec<ExtensionOrderInput>>,
        before: Option<Cursor>,
        after: Option<Cursor>,
        first: Option<i32>,
        last: Option<i32>,
        offset: Option<i32>,
    ) -> Gql<NodeList<Extension>> {
        let mut list = extensions(state(ctx)?, false).await?;
        list.retain(|e| condition.as_ref().is_none_or(|c| c.ok(e)) && filter.as_ref().is_none_or(|f| f.ok(e)));
        ExtensionOrderBy::sort(&mut list, order, order_by, order_by_type);
        Ok(NodeList::cut(list, Paging { before, after, first, last, offset }))
    }

    async fn extension_store(&self, ctx: &Context<'_>, index_url: String) -> Gql<ExtensionStore> {
        stores(state(ctx)?).await?.into_iter().find(|s| s.0.url == index_url).ok_or_else(|| not_found("extension store").into())
    }

    #[allow(clippy::too_many_arguments)]
    async fn extension_stores(
        &self,
        ctx: &Context<'_>,
        condition: Option<ExtensionStoreConditionInput>,
        filter: Option<ExtensionStoreFilterInput>,
        order: Option<Vec<ExtensionStoreOrderInput>>,
        before: Option<Cursor>,
        after: Option<Cursor>,
        first: Option<i32>,
        last: Option<i32>,
        offset: Option<i32>,
    ) -> Gql<NodeList<ExtensionStore>> {
        let mut list = stores(state(ctx)?).await?;
        list.retain(|s| condition.as_ref().is_none_or(|c| c.ok(s)) && filter.as_ref().is_none_or(|f| f.ok(s)));
        ExtensionStoreOrderBy::sort(&mut list, order, None, None);
        Ok(NodeList::cut(list, Paging { before, after, first, last, offset }))
    }

    async fn source(&self, ctx: &Context<'_>, id: LongString) -> Gql<Source> {
        source(state(ctx)?, id).await
    }

    #[allow(clippy::too_many_arguments)]
    async fn sources(
        &self,
        ctx: &Context<'_>,
        condition: Option<SourceConditionInput>,
        filter: Option<SourceFilterInput>,
        order_by: Option<SourceOrderBy>,
        order_by_type: Option<SortOrder>,
        order: Option<Vec<SourceOrderInput>>,
        before: Option<Cursor>,
        after: Option<Cursor>,
        first: Option<i32>,
        last: Option<i32>,
        offset: Option<i32>,
    ) -> Gql<NodeList<Source>> {
        let rows = with_store(state(ctx)?, |s| s.sources()).await?;
        let online = rows.into_iter().map(|r| Source { id: r.id, row: Some(Arc::new(r)) });
        let mut list: Vec<Source> = std::iter::once(Source { id: LOCAL, row: None }).chain(online).collect();
        list.retain(|s| condition.as_ref().is_none_or(|c| c.ok(s)) && filter.as_ref().is_none_or(|f| f.ok(s)));
        SourceOrderBy::sort(&mut list, order, order_by, order_by_type);
        Ok(NodeList::cut(list, Paging { before, after, first, last, offset }))
    }
}

// ---- Mutations

#[derive(InputObject, Clone, Copy)]
struct UpdateExtensionPatchInput {
    install: Option<bool>,
    update: Option<bool>,
    uninstall: Option<bool>,
}

inputs! {
    FetchExtensionsInput {}
    UpdateExtensionInput { id: String, patch: UpdateExtensionPatchInput }
    UpdateExtensionsInput { ids: Vec<String>, patch: UpdateExtensionPatchInput }
    InstallExternalExtensionInput { extension_file: Upload }
    AddExtensionStoreInput { index_url: String }
    RemoveExtensionStoreInput { index_url: String }
    UpdateSourcePreferenceInput { source: LongString, change: SourcePreferenceChangeInput }
}

payloads! {
    FetchExtensionsPayload { extensions: Vec<Extension>, extension_stores: Vec<ExtensionStore> }
    UpdateExtensionPayload { extension: Option<Extension> }
    UpdateExtensionsPayload { extensions: Vec<Extension> }
    InstallExternalExtensionPayload { extension: Extension }
    AddExtensionStorePayload { extension_store: ExtensionStore }
    RemoveExtensionStorePayload { extension_store: Option<ExtensionStore> }
    UpdateSourcePreferencePayload { preferences: Vec<Preference>, source: Source }
}

async fn patch_extension(st: &Here, pkg: &str, p: UpdateExtensionPatchInput) -> Gql<()> {
    let (app, id) = (State(st.app.clone()), Path(pkg.to_owned()));
    if p.uninstall == Some(true) {
        own::uninstall(app, id).await?;
    } else if p.install == Some(true) || p.update == Some(true) {
        let _ = own::install(app, id).await?;
    }
    Ok(())
}

#[derive(Default)]
pub(super) struct SourceMutation;

#[Object]
impl SourceMutation {
    /// Asks the repositories again.
    async fn fetch_extensions(&self, ctx: &Context<'_>, input: FetchExtensionsInput) -> Gql<FetchExtensionsPayload> {
        let st = state(ctx)?;
        let extensions = extensions(st, true).await?;
        Ok(FetchExtensionsPayload { client_mutation_id: input.client_mutation_id, extensions, extension_stores: stores(st).await? })
    }

    async fn update_extension(&self, ctx: &Context<'_>, input: UpdateExtensionInput) -> Gql<UpdateExtensionPayload> {
        let st = state(ctx)?;
        patch_extension(st, &input.id, input.patch).await?;
        let extension = extensions(st, false).await?.into_iter().find(|e| e.pkg == input.id);
        Ok(UpdateExtensionPayload { client_mutation_id: input.client_mutation_id, extension })
    }

    async fn update_extensions(&self, ctx: &Context<'_>, input: UpdateExtensionsInput) -> Gql<UpdateExtensionsPayload> {
        let st = state(ctx)?;
        for id in &input.ids {
            patch_extension(st, id, input.patch).await?;
        }
        let extensions = extensions(st, false).await?.into_iter().filter(|e| input.ids.contains(&e.pkg)).collect();
        Ok(UpdateExtensionsPayload { client_mutation_id: input.client_mutation_id, extensions })
    }

    /// Installs an extension file (.apk or .jar) the client sends.
    async fn install_external_extension(
        &self,
        ctx: &Context<'_>,
        input: InstallExternalExtensionInput,
    ) -> Gql<InstallExternalExtensionPayload> {
        let st = state(ctx)?;
        let sent = input.extension_file.value(ctx)?;
        let kind = if sent.filename.to_ascii_lowercase().ends_with(".jar") { "jar" } else { "apk" };
        let dir = st.bridge_data.join("tmp");
        let file = dir.join(format!("sent-{}.{kind}", crate::api::now()));
        std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&file, &sent.content))?;
        let info = own::install_file(st, &file, None).await?;
        let extension = extension(st, &info.pkg).await?;
        Ok(InstallExternalExtensionPayload { client_mutation_id: input.client_mutation_id, extension })
    }

    async fn add_extension_store(&self, ctx: &Context<'_>, input: AddExtensionStoreInput) -> Gql<AddExtensionStorePayload> {
        let st = state(ctx)?;
        let before = own::repo_urls(st).await?;
        let mut urls = before.clone();
        urls.push(input.index_url.clone());
        own::set_repos(State(st.app.clone()), Json(own::Repos { urls })).await?;
        let added = stores(st).await?.into_iter().find(|s| s.0.url == input.index_url.trim());
        // One that cannot be read is not kept.
        if let Some(why) = added.as_ref().and_then(|s| s.0.error.clone()) {
            own::set_repos(State(st.app.clone()), Json(own::Repos { urls: before })).await?;
            return Err(async_graphql::Error::new(why));
        }
        let extension_store = added.ok_or_else(|| not_found("extension store"))?;
        Ok(AddExtensionStorePayload { client_mutation_id: input.client_mutation_id, extension_store })
    }

    async fn remove_extension_store(&self, ctx: &Context<'_>, input: RemoveExtensionStoreInput) -> Gql<RemoveExtensionStorePayload> {
        let st = state(ctx)?;
        let extension_store = stores(st).await?.into_iter().find(|s| s.0.url == input.index_url);
        let urls = own::repo_urls(st).await?.into_iter().filter(|u| *u != input.index_url).collect();
        own::set_repos(State(st.app.clone()), Json(own::Repos { urls })).await?;
        Ok(RemoveExtensionStorePayload { client_mutation_id: input.client_mutation_id, extension_store })
    }

    async fn update_source_preference(&self, ctx: &Context<'_>, input: UpdateSourcePreferenceInput) -> Gql<UpdateSourcePreferencePayload> {
        let (st, c) = (state(ctx)?, input.change);
        let source = source(st, input.source).await?;
        let value = match (c.switch_state.or(c.check_box_state), c.edit_text_state.or(c.list_state), c.multi_select_state) {
            (Some(on), ..) => json!(on),
            (_, Some(text), _) => json!(text),
            (_, _, Some(set)) => json!(set),
            _ => return Err(refused("The change names no value.")),
        };
        let list = source.ask(st, "set_preference", json!({ "index": c.position, "value": value })).await?;
        // What it answered before may no longer hold.
        st.answers.clear();
        Ok(UpdateSourcePreferencePayload { client_mutation_id: input.client_mutation_id, preferences: preferences(&list), source })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_and_settings_as_the_helper_lists_them() {
        let f = filters(&json!([
            { "type": "group", "name": "Genre", "state": [{ "type": "tristate", "name": "Action", "state": 2 }] },
            { "type": "sort", "name": "Order", "values": ["A", "B"], "state": null },
        ]));
        assert!(matches!(&f[0], Filter::Group(g) if matches!(&g.filters[0], Filter::TriState(t) if t.default == TriState::Exclude)));
        assert!(matches!(&f[1], Filter::Sort(s) if s.default.is_none() && s.values.len() == 2));
        let p = preferences(&json!([
            { "type": "multi", "key": "k", "value": ["a"], "entries": ["A"], "entry_values": ["a"], "enabled": true, "visible": false },
        ]));
        assert!(matches!(&p[0], Preference::MultiSelect(m) if m.current_value == Some(vec!["a".into()]) && !m.visible));
        let inner = FilterChangeInput {
            position: 3,
            tri_state: Some(TriState::Include),
            select_state: None,
            text_state: None,
            check_box_state: None,
            sort_state: None,
            group_change: None,
        };
        let outer = FilterChangeInput { position: 1, tri_state: None, group_change: Some(Box::new(inner)), ..blank() };
        assert_eq!(outer.change(), json!({ "index": 1, "state": [{ "index": 3, "state": 1 }] }));
    }

    fn blank() -> FilterChangeInput {
        let (select_state, text_state, check_box_state) = (None, None, None);
        FilterChangeInput { position: 0, select_state, text_state, check_box_state, tri_state: None, sort_state: None, group_change: None }
    }
}
