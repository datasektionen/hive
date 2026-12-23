use std::collections::BTreeSet;

use chrono::{Datelike, Months};
use rocket::{State, serde::json::Json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    api::{
        HiveApiPermission,
        v1::{DetailedMember, TaggedGroup},
    },
    darkmode::DarkmodeClient,
    dto::{
        groups::{AddMemberDto, GroupRefDto},
        tags::{AssignTagToGroupDto, AssignTagWithApiDto},
    },
    errors::{AppError, AppResult},
    guards::{actor::Actor, api::consumer::ApiConsumer, lang::Language, perms::PermsEvaluator},
    perms::{HivePermission, SystemsScope, UpperBoundScope},
    routing::RouteTree,
    services::{
        groups::{self, AuthorityInGroup},
        tags,
    },
};

async fn is_authorized_to_view_group(
    group_id: &str,
    group_domain: &str,
    perms: &PermsEvaluator,
    consumer: ApiConsumer,
    actor: Actor,
    db: &State<PgPool>,
) -> AppResult<bool> {
    let has_authority = groups::details::require_authority(
        AuthorityInGroup::View,
        group_id,
        group_domain,
        db.inner(),
        perms,
        &actor,
    )
    .await
    .is_ok();

    if has_authority {
        return Ok(true);
    }

    let has_list_tagged = consumer
        .require(HiveApiPermission::ListTagged, db.inner())
        .await
        .is_ok();

    let tagged_for_system =
        groups::tags::is_tagged_for_system(group_id, group_domain, &consumer.system_id, db.inner())
            .await?;

    if has_list_tagged && tagged_for_system {
        return Ok(true);
    }

    Err(AppError::NotAllowed(HivePermission::ApiListTagged))
}

pub fn routes() -> RouteTree {
    rocket::routes![
        tagged_group_members,
        tagged_group_members_detailed,
        add_tagged_member,
        delete_tagged_member,
        tagged_group_content,
        add_tagged_group_content,
        delete_tagged_group_content
    ]
    .into()
}

#[rocket::get("/group/<group_domain>/<group_id>/members")]
async fn tagged_group_members(
    group_id: &str,
    group_domain: &str,
    consumer: ApiConsumer,
    perms: &PermsEvaluator,
    darkmode: &State<Option<DarkmodeClient>>,
    db: &State<PgPool>,
) -> AppResult<Json<BTreeSet<String>>> {
    let actor = Actor::Api(consumer.clone());

    is_authorized_to_view_group(group_id, group_domain, perms, consumer, actor, db).await?;

    let hidden_users = groups::members::get_hidden_members(darkmode, db.inner()).await?;

    let members = groups::members::get_all_members(group_id, group_domain, db.inner(), None)
        .await?
        .into_iter()
        .filter_map(|member| {
            if hidden_users.get(&member.username).is_none() {
                Some(member.username)
            } else {
                None
            }
        })
        .collect(); // BTreeSet orders and removes duplicates

    Ok(Json(members))
}

#[rocket::get("/group/<group_domain>/<group_id>/members/details")]
async fn tagged_group_members_detailed(
    group_id: &str,
    group_domain: &str,
    consumer: ApiConsumer,
    perms: &PermsEvaluator,
    darkmode: &State<Option<DarkmodeClient>>,
    db: &State<PgPool>,
) -> AppResult<Json<BTreeSet<DetailedMember>>> {
    let actor = Actor::Api(consumer.clone());

    is_authorized_to_view_group(group_id, group_domain, perms, consumer, actor, db).await?;

    let hidden_users = groups::members::get_hidden_members(darkmode, db.inner()).await?;

    let mut direct_members = groups::members::get_direct_members(
        group_id,
        group_domain,
        false,
        None::<Months>,
        db.inner(),
        None,
    )
    .await?;

    let sub_groups =
        groups::members::get_direct_subgroups(group_id, group_domain, db.inner()).await?;

    let mut indirect_members = Vec::new();

    for sub_group in sub_groups {
        let mut sub_members = groups::members::get_all_members(
            &sub_group.group.id,
            &sub_group.group.domain,
            db.inner(),
            None,
        )
        .await?;

        indirect_members.append(&mut sub_members);
    }

    direct_members.append(&mut indirect_members);

    let members = direct_members
        .into_iter()
        .filter_map(|member| {
            if hidden_users.get(&member.username).is_none() {
                Some(member)
            } else {
                None
            }
        })
        .map(DetailedMember::from)
        .collect();

    Ok(Json(members))
}

#[rocket::post("/group/<group_domain>/<group_id>/members", data = "<dto>")]
async fn add_tagged_member<'v>(
    group_id: &str,
    group_domain: &str,
    dto: Json<AddMemberDto<'v>>,
    consumer: ApiConsumer,
    perms: &PermsEvaluator,
    db: &State<PgPool>,
) -> AppResult<Json<DetailedMember>> {
    let actor = Actor::Api(consumer);

    groups::details::require_authority(
        AuthorityInGroup::ManageMembers,
        group_id,
        group_domain,
        db.inner(),
        perms,
        &actor,
    )
    .await?;

    let is_within_appointment_bounds = groups::members::check_appointment_bounds(
        &dto.until.0,
        group_id,
        group_domain,
        perms,
        db.inner(),
    )
    .await?;

    if !is_within_appointment_bounds {
        return Err(AppError::NotAllowed(HivePermission::LongTermAppointment(
            UpperBoundScope::UpTo(((dto.until.0 - dto.from.0).num_days() / 12) as u8),
        )));
    }

    let result =
        groups::members::add_member(group_id, group_domain, &dto, db.inner(), None, &actor).await?;

    Ok(Json(result.into()))
}

#[rocket::delete("/group/<group_domain>/<group_id>/members/<membership_id>")]
async fn delete_tagged_member(
    group_id: &str,
    group_domain: &str,
    membership_id: Uuid,
    consumer: ApiConsumer,
    perms: &PermsEvaluator,
    db: &State<PgPool>,
) -> AppResult<()> {
    let actor = Actor::Api(consumer);

    groups::details::require_authority(
        AuthorityInGroup::ManageMembers,
        group_id,
        group_domain,
        db.inner(),
        perms,
        &actor,
    )
    .await?;

    groups::members::remove_member(&membership_id, group_id, group_domain, db.inner(), &actor)
        .await?;

    Ok(())
}

#[rocket::get("/group/<group_domain>/<group_id>/tag/<tag_id>")]
async fn tagged_group_content(
    group_id: &str,
    group_domain: &str,
    tag_id: &str,
    consumer: ApiConsumer,
    db: &State<PgPool>,
) -> AppResult<Json<BTreeSet<String>>> {
    consumer
        .require(HiveApiPermission::ListTagged, db.inner())
        .await?;

    let content = groups::tags::list_tagged_content(
        group_id,
        group_domain,
        &consumer.system_id,
        tag_id,
        db.inner(),
    )
    .await?
    .into_iter()
    .collect();

    Ok(Json(content))
}

#[rocket::post("/group/<group_domain>/<group_id>/tag?<lang>", data = "<tag>")]
async fn add_tagged_group_content<'v>(
    group_id: &str,
    group_domain: &str,
    tag: Json<AssignTagWithApiDto<'v>>,
    lang: Option<Language>,
    consumer: ApiConsumer,
    perms: &PermsEvaluator,
    db: &State<PgPool>,
) -> AppResult<Json<TaggedGroup>> {
    let system_id = consumer.system_id.clone();

    let min = HivePermission::AssignTags(SystemsScope::Id(system_id.clone()));
    perms.require(min).await?;

    let actor = Actor::Api(consumer);

    let _ = tags::require_one(&system_id.clone(), &tag.tag, db.inner()).await?;

    let dto = AssignTagToGroupDto {
        group: GroupRefDto {
            id: group_id,
            domain: group_domain,
        },
        content: tag.content,
    };

    let assignment = tags::assign_to_group(
        &system_id,
        &tag.tag,
        &dto,
        lang.as_ref(),
        db.inner(),
        &actor,
    )
    .await?;

    Ok(Json(assignment.into()))
}

// Should add an endpoint to remove tags without content

#[rocket::delete("/group/<group_domain>/<group_id>/tag/<tag_id>/content/<tag_content>")]
async fn delete_tagged_group_content(
    group_id: &str,
    group_domain: &str,
    tag_id: &str,
    tag_content: &str,
    consumer: ApiConsumer,
    perms: &PermsEvaluator,
    db: &State<PgPool>,
) -> AppResult<()> {
    let system_id = consumer.system_id.clone();

    let min = HivePermission::AssignTags(SystemsScope::Id(system_id.clone()));
    perms.require(min).await?;

    let actor = Actor::Api(consumer);

    tags::unassign_with_content(
        group_id,
        group_domain,
        &system_id,
        tag_id,
        tag_content,
        db.inner(),
        perms,
        &actor,
    )
    .await?;

    Ok(())
}
