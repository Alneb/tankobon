//! What clients keep on the server for themselves: small texts by key, for the whole of it or for one category, series,
//! chapter or source. tankobon does not look at them. They are rows of the settings table, `meta/<of>/<id>/<key>`.

use super::filter::{StringFilterInput, condition, filters, order};
use super::library::{Category, Chapter, Manga, category, chapter, manga};
use super::sources::{Source, source};
use super::{Cursor, Gql, Here, LongString, NodeList, Paging, SortOrder, inputs, payloads, refused, state};
use crate::api::{not_found, with_store};
use async_graphql::{Context, InputObject, Interface, Object, SimpleObject};
use std::cmp::Ordering;

const MAX_KEY: usize = 1000;
const MAX_VALUE: usize = 1 << 20;

/// One kind of thing texts are kept for.
pub(super) trait Meta: Sized + Send + 'static {
    type Id: Copy + std::fmt::Display + Send;
    const OF: &'static str;
    fn new(id: Self::Id, key: String, value: String) -> Self;
}

fn prefix<M: Meta>(id: M::Id) -> String {
    format!("meta/{}/{id}/", M::OF)
}

/// What is kept for one thing. A guest is shown none: it is the owner's apps' own.
pub(super) async fn metas<M: Meta>(st: &Here, id: M::Id) -> Gql<Vec<M>> {
    if st.guest() {
        return Ok(Vec::new());
    }
    let p = prefix::<M>(id);
    let rows = with_store(st, move |s| s.settings_under(&p)).await?;
    Ok(rows.into_iter().map(|(k, v)| M::new(id, k, v)).collect())
}

async fn put<M: Meta>(st: &Here, id: M::Id, key: String, value: String) -> Gql<M> {
    if key.is_empty() || key.len() > MAX_KEY || value.len() > MAX_VALUE {
        return Err(refused("The key or the value is too long."));
    }
    let (at, v) = (prefix::<M>(id) + &key, value.clone());
    with_store(st, move |s| s.set_setting(&at, &v)).await?;
    Ok(M::new(id, key, value))
}

/// Deletes the texts whose key is one of `keys` or starts with one of `prefixes`, and answers them.
async fn drop<M: Meta>(st: &Here, id: M::Id, keys: Vec<String>, prefixes: Vec<String>) -> Gql<Vec<M>> {
    let p = prefix::<M>(id);
    let gone = with_store(st, move |s| {
        let mut gone = s.settings_under(&p)?;
        gone.retain(|(k, _)| keys.contains(k) || prefixes.iter().any(|x| k.starts_with(x.as_str())));
        for (k, _) in &gone {
            s.delete_setting(&(p.clone() + k))?;
        }
        Ok(gone)
    })
    .await?;
    Ok(gone.into_iter().map(|(k, v)| M::new(id, k, v)).collect())
}

/// Any of them.
#[allow(clippy::duplicated_attributes)] // two fields of one type
#[derive(Interface)]
#[graphql(field(name = "key", ty = "&String"), field(name = "value", ty = "&String"))]
#[allow(dead_code)] // clients name it in fragments; nothing answers with it
pub(super) enum MetaType {
    Global(GlobalMeta),
    Category(CategoryMeta),
    Chapter(ChapterMeta),
    Manga(MangaMeta),
    Source(SourceMeta),
}

#[derive(InputObject, Clone)]
struct MetaInput {
    key: String,
    value: String,
}

// ---- For the whole of it

#[derive(SimpleObject, Clone)]
#[graphql(name = "GlobalMetaType")]
pub(super) struct GlobalMeta {
    key: String,
    value: String,
}

impl Meta for GlobalMeta {
    type Id = i64;
    const OF: &'static str = "global";
    fn new(_: i64, key: String, value: String) -> Self {
        GlobalMeta { key, value }
    }
}

filters!(MetaFilterInput for GlobalMeta {
    key: StringFilterInput => |f, m| f.ok(Some(&m.key));
    value: StringFilterInput => |f, m| f.ok(Some(&m.value));
});

condition!(MetaConditionInput for GlobalMeta {
    key: String => |x, m| *x == m.key;
    value: String => |x, m| *x == m.value;
});

order!(MetaOrderBy, MetaOrderInput for GlobalMeta {
    Key => |a, b| a.key.cmp(&b.key);
    Value => |a, b| a.value.cmp(&b.value);
});

#[derive(Default)]
pub(super) struct MetaQuery;

#[Object]
impl MetaQuery {
    async fn meta(&self, ctx: &Context<'_>, key: String) -> Gql<GlobalMeta> {
        let all = metas::<GlobalMeta>(state(ctx)?, 0).await?;
        all.into_iter().find(|m| m.key == key).ok_or_else(|| not_found("meta").into())
    }

    #[allow(clippy::too_many_arguments)]
    async fn metas(
        &self,
        ctx: &Context<'_>,
        condition: Option<MetaConditionInput>,
        filter: Option<MetaFilterInput>,
        order_by: Option<MetaOrderBy>,
        order_by_type: Option<SortOrder>,
        order: Option<Vec<MetaOrderInput>>,
        before: Option<Cursor>,
        after: Option<Cursor>,
        first: Option<i32>,
        last: Option<i32>,
        offset: Option<i32>,
    ) -> Gql<NodeList<GlobalMeta>> {
        let mut list = metas::<GlobalMeta>(state(ctx)?, 0).await?;
        list.retain(|m| condition.as_ref().is_none_or(|c| c.ok(m)) && filter.as_ref().is_none_or(|f| f.ok(m)));
        MetaOrderBy::sort(&mut list, order, order_by, order_by_type);
        Ok(NodeList::cut(list, Paging { before, after, first, last, offset }))
    }
}

#[derive(InputObject)]
struct GlobalMetaTypeInput {
    key: String,
    value: String,
}

inputs! {
    SetGlobalMetaInput { meta: GlobalMetaTypeInput }
    SetGlobalMetasInput { metas: Vec<MetaInput> }
    DeleteGlobalMetaInput { key: String }
    DeleteGlobalMetasInput { keys: Option<Vec<String>>, prefixes: Option<Vec<String>> }
}

payloads! {
    SetGlobalMetaPayload { meta: GlobalMeta }
    SetGlobalMetasPayload { metas: Vec<GlobalMeta> }
    DeleteGlobalMetaPayload { meta: Option<GlobalMeta> }
    DeleteGlobalMetasPayload { metas: Vec<GlobalMeta> }
}

#[derive(Default)]
pub(super) struct GlobalMetaMutation;

#[Object]
impl GlobalMetaMutation {
    async fn set_global_meta(&self, ctx: &Context<'_>, input: SetGlobalMetaInput) -> Gql<SetGlobalMetaPayload> {
        let meta = put(state(ctx)?, 0, input.meta.key, input.meta.value).await?;
        Ok(SetGlobalMetaPayload { client_mutation_id: input.client_mutation_id, meta })
    }

    async fn set_global_metas(&self, ctx: &Context<'_>, input: SetGlobalMetasInput) -> Gql<SetGlobalMetasPayload> {
        let mut metas = Vec::with_capacity(input.metas.len());
        for m in input.metas {
            metas.push(put(state(ctx)?, 0, m.key, m.value).await?);
        }
        Ok(SetGlobalMetasPayload { client_mutation_id: input.client_mutation_id, metas })
    }

    async fn delete_global_meta(&self, ctx: &Context<'_>, input: DeleteGlobalMetaInput) -> Gql<DeleteGlobalMetaPayload> {
        let meta = drop(state(ctx)?, 0, vec![input.key], Vec::new()).await?.pop();
        Ok(DeleteGlobalMetaPayload { client_mutation_id: input.client_mutation_id, meta })
    }

    async fn delete_global_metas(&self, ctx: &Context<'_>, input: DeleteGlobalMetasInput) -> Gql<DeleteGlobalMetasPayload> {
        let metas = drop(state(ctx)?, 0, input.keys.unwrap_or_default(), input.prefixes.unwrap_or_default()).await?;
        Ok(DeleteGlobalMetasPayload { client_mutation_id: input.client_mutation_id, metas })
    }
}

// ---- For one thing: the same types and mutations four times over

macro_rules! meta {
    (
        $meta:ident $type:literal of $of:literal: $one:ident $many:ident $owner:ident $get:ident,
        $id:ident $ids:ident: $idt:ty, deleted: $deleted:ty,
        $mutation:ident { $set:ident $sets:ident $delete:ident $deletes:ident },
        $typein:ident $setin:ident $setsitem:ident $setsin:ident $delin:ident $delsitem:ident $delsin:ident,
        $setout:ident $setsout:ident $delout:ident $delsout:ident
    ) => {
        #[derive(SimpleObject, Clone)]
        #[graphql(complex, name = $type)]
        pub(super) struct $meta {
            $id: $idt,
            key: String,
            value: String,
        }

        #[async_graphql::ComplexObject]
        impl $meta {
            async fn $one(&self, ctx: &Context<'_>) -> Gql<$owner> {
                $get(state(ctx)?, self.$id).await
            }
        }

        impl Meta for $meta {
            type Id = $idt;
            const OF: &'static str = $of;
            fn new($id: $idt, key: String, value: String) -> Self {
                $meta { $id, key, value }
            }
        }

        #[derive(InputObject)]
        struct $typein {
            $id: $idt,
            key: String,
            value: String,
        }

        #[derive(InputObject)]
        struct $setsitem {
            $ids: Vec<$idt>,
            metas: Vec<MetaInput>,
        }

        #[derive(InputObject)]
        struct $delsitem {
            $ids: Vec<$idt>,
            keys: Option<Vec<String>>,
            prefixes: Option<Vec<String>>,
        }

        inputs! {
            $setin { meta: $typein }
            $setsin { items: Vec<$setsitem> }
            $delin { $id: $idt, key: String }
            $delsin { items: Vec<$delsitem> }
        }

        payloads! {
            $setout { meta: $meta }
            $setsout { metas: Vec<$meta>, $many: Vec<$owner> }
            $delout { meta: Option<$meta>, $one: $deleted }
            $delsout { metas: Vec<$meta>, $many: Vec<$owner> }
        }

        #[derive(Default)]
        pub(super) struct $mutation;

        #[Object]
        impl $mutation {
            async fn $set(&self, ctx: &Context<'_>, input: $setin) -> Gql<$setout> {
                let st = state(ctx)?;
                // Nothing is kept for what is not there.
                $get(st, input.meta.$id).await?;
                let meta = put(st, input.meta.$id, input.meta.key, input.meta.value).await?;
                Ok($setout { client_mutation_id: input.client_mutation_id, meta })
            }

            async fn $sets(&self, ctx: &Context<'_>, input: $setsin) -> Gql<$setsout> {
                let st = state(ctx)?;
                let (mut metas, mut $many) = (Vec::new(), Vec::new());
                for item in input.items {
                    for id in item.$ids {
                        $many.push($get(st, id).await?);
                        for m in &item.metas {
                            metas.push(put(st, id, m.key.clone(), m.value.clone()).await?);
                        }
                    }
                }
                Ok($setsout { client_mutation_id: input.client_mutation_id, metas, $many })
            }

            async fn $delete(&self, ctx: &Context<'_>, input: $delin) -> Gql<$delout> {
                let st = state(ctx)?;
                let meta = drop(st, input.$id, vec![input.key], Vec::new()).await?.pop();
                Ok($delout { client_mutation_id: input.client_mutation_id, meta, $one: $get(st, input.$id).await?.into() })
            }

            async fn $deletes(&self, ctx: &Context<'_>, input: $delsin) -> Gql<$delsout> {
                let st = state(ctx)?;
                let (mut metas, mut $many) = (Vec::new(), Vec::new());
                for item in input.items {
                    let (keys, prefixes) = (item.keys.unwrap_or_default(), item.prefixes.unwrap_or_default());
                    for id in item.$ids {
                        metas.extend(drop(st, id, keys.clone(), prefixes.clone()).await?);
                        $many.push($get(st, id).await?);
                    }
                }
                Ok($delsout { client_mutation_id: input.client_mutation_id, metas, $many })
            }
        }
    };
}

meta!(
    CategoryMeta "CategoryMetaType" of "category": category categories Category category,
    category_id category_ids: i64, deleted: Category,
    CategoryMetaMutation { set_category_meta set_category_metas delete_category_meta delete_category_metas },
    CategoryMetaTypeInput SetCategoryMetaInput SetCategoryMetasItemInput SetCategoryMetasInput
    DeleteCategoryMetaInput DeleteCategoryMetasItemInput DeleteCategoryMetasInput,
    SetCategoryMetaPayload SetCategoryMetasPayload DeleteCategoryMetaPayload DeleteCategoryMetasPayload
);
meta!(
    ChapterMeta "ChapterMetaType" of "chapter": chapter chapters Chapter chapter,
    chapter_id chapter_ids: i64, deleted: Chapter,
    ChapterMetaMutation { set_chapter_meta set_chapter_metas delete_chapter_meta delete_chapter_metas },
    ChapterMetaTypeInput SetChapterMetaInput SetChapterMetasItemInput SetChapterMetasInput
    DeleteChapterMetaInput DeleteChapterMetasItemInput DeleteChapterMetasInput,
    SetChapterMetaPayload SetChapterMetasPayload DeleteChapterMetaPayload DeleteChapterMetasPayload
);
meta!(
    MangaMeta "MangaMetaType" of "manga": manga mangas Manga manga,
    manga_id manga_ids: i64, deleted: Manga,
    MangaMetaMutation { set_manga_meta set_manga_metas delete_manga_meta delete_manga_metas },
    MangaMetaTypeInput SetMangaMetaInput SetMangaMetasItemInput SetMangaMetasInput
    DeleteMangaMetaInput DeleteMangaMetasItemInput DeleteMangaMetasInput,
    SetMangaMetaPayload SetMangaMetasPayload DeleteMangaMetaPayload DeleteMangaMetasPayload
);
meta!(
    SourceMeta "SourceMetaType" of "source": source sources Source source,
    source_id source_ids: LongString, deleted: Option<Source>,
    SourceMetaMutation { set_source_meta set_source_metas delete_source_meta delete_source_metas },
    SourceMetaTypeInput SetSourceMetaInput SetSourceMetasItemInput SetSourceMetasInput
    DeleteSourceMetaInput DeleteSourceMetasItemInput DeleteSourceMetasInput,
    SetSourceMetaPayload SetSourceMetasPayload DeleteSourceMetaPayload DeleteSourceMetasPayload
);
