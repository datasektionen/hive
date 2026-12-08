use std::collections::{BTreeSet, HashSet};

use chrono::Months;
use rocket::{State, serde::json::Json};
use sqlx::PgPool;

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

async fn require_api_list_tagged_group(
    group_id: &str,
    group_domain: &str,
    consumer: &ApiConsumer,
    db: &State<PgPool>,
) -> AppResult<()> {
    consumer
        .require(HiveApiPermission::ListTagged, db.inner())
        .await?;

    require_group_tagged_for_system(group_id, group_domain, consumer, db).await
}

async fn require_group_tagged_for_system(
    group_id: &str,
    group_domain: &str,
    consumer: &ApiConsumer,
    db: &State<PgPool>,
) -> AppResult<()> {
    let tagged_for_system =
        groups::tags::is_tagged_for_system(group_id, group_domain, &consumer.system_id, db.inner())
            .await?;

    if !tagged_for_system {
        Err(AppError::NotAllowed(HivePermission::ApiListTagged))
    } else {
        Ok(())
    }
}

pub fn routes() -> RouteTree {
    rocket::routes![
        tagged_group_members,
        tagged_group_members_detailed,
        tagged_group_managers,
        add_tagged_member,
        delete_tagged_member,
        tagged_group_content,
        add_tagged_group_content,
        add_external_email,
        delete_tagged_group_content
    ]
    .into()
}

#[rocket::get("/group/<group_domain>/<group_id>/members")]
async fn tagged_group_members(
    group_id: &str,
    group_domain: &str,
    consumer: ApiConsumer,
    darkmode: &State<Option<DarkmodeClient>>,
    db: &State<PgPool>,
) -> AppResult<Json<BTreeSet<String>>> {
    require_api_list_tagged_group(group_id, group_domain, &consumer, db).await?;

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
    darkmode: &State<Option<DarkmodeClient>>,
    db: &State<PgPool>,
) -> AppResult<Json<BTreeSet<DetailedMember>>> {
    require_api_list_tagged_group(group_id, group_domain, &consumer, db).await?;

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

    let mut effective_members =
        groups::members::get_all_members(group_id, group_domain, db.inner(), None).await?;
    let effective_managers: HashSet<String> = effective_members
        .iter()
        .filter(|member| member.manager)
        .map(|member| member.username.clone())
        .collect();
    let direct_usernames: HashSet<String> = direct_members
        .iter()
        .map(|member| member.username.clone())
        .collect();

    for member in &mut direct_members {
        member.manager = effective_managers.contains(&member.username);
    }

    effective_members.retain(|member| !direct_usernames.contains(&member.username));
    direct_members.append(&mut effective_members);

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

#[rocket::get("/group/<group_domain>/<group_id>/managers")]
async fn tagged_group_managers(
    group_id: &str,
    group_domain: &str,
    consumer: ApiConsumer,
    darkmode: &State<Option<DarkmodeClient>>,
    db: &State<PgPool>,
) -> AppResult<Json<BTreeSet<String>>> {
    require_api_list_tagged_group(group_id, group_domain, &consumer, db).await?;

    let hidden_users = groups::members::get_hidden_members(darkmode, db.inner()).await?;
    let managers = groups::members::get_managers(group_id, group_domain, db.inner())
        .await?
        .into_iter()
        .filter(|username| !hidden_users.contains(username))
        .collect();

    Ok(Json(managers))
}

#[rocket::post("/group/<group_domain>/<group_id>/members", data = "<dto>")]
async fn add_tagged_member<'v>(
    group_id: &str,
    group_domain: &str,
    dto: Json<AddMemberDto<'v>>,
    consumer: ApiConsumer,
    db: &State<PgPool>,
) -> AppResult<Json<DetailedMember>> {
    let username: &str = (&dto.username).into();
    if !crate::dto::username_is_valid(username) || dto.from.0 > dto.until.0 {
        return Err(AppError::InvalidMembershipInput);
    }

    let perms = PermsEvaluator::for_api(consumer.clone(), db.inner().clone());
    require_group_tagged_for_system(group_id, group_domain, &consumer, db).await?;
    let actor = Actor::Api(consumer);

    groups::details::require_authority(
        AuthorityInGroup::ManageMembers,
        group_id,
        group_domain,
        db.inner(),
        &perms,
        &actor,
    )
    .await?;

    let is_within_appointment_bounds = groups::members::check_appointment_bounds(
        &dto.until.0,
        group_id,
        group_domain,
        &perms,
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

#[rocket::delete("/group/<group_domain>/<group_id>/members/<username>")]
async fn delete_tagged_member(
    group_id: &str,
    group_domain: &str,
    username: &str,
    consumer: ApiConsumer,
    db: &State<PgPool>,
) -> AppResult<()> {
    let perms = PermsEvaluator::for_api(consumer.clone(), db.inner().clone());
    require_group_tagged_for_system(group_id, group_domain, &consumer, db).await?;
    let actor = Actor::Api(consumer);

    groups::details::require_authority(
        AuthorityInGroup::ManageMembers,
        group_id,
        group_domain,
        db.inner(),
        &perms,
        &actor,
    )
    .await?;

    groups::members::remove_members_by_username(
        username,
        group_id,
        group_domain,
        db.inner(),
        &actor,
    )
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
    require_api_list_tagged_group(group_id, group_domain, &consumer, db).await?;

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
    db: &State<PgPool>,
) -> AppResult<Json<TaggedGroup>> {
    let system_id = consumer.system_id.clone();
    let tag_id: &str = (&tag.tag).into();
    let perms = PermsEvaluator::for_api(consumer.clone(), db.inner().clone());
    require_group_tagged_for_system(group_id, group_domain, &consumer, db).await?;

    let min = HivePermission::AssignTags(SystemsScope::Id(system_id.clone()));
    perms.require(min).await?;

    let actor = Actor::Api(consumer);

    if tag_id == "external-email-user" {
        groups::details::require_authority(
            AuthorityInGroup::ManageMembers,
            group_id,
            group_domain,
            db.inner(),
            &perms,
            &actor,
        )
        .await?;
    }

    let _ = tags::require_one(&system_id, tag_id, db.inner()).await?;

    let dto = AssignTagToGroupDto {
        group: GroupRefDto {
            id: group_id,
            domain: group_domain,
        },
        content: tag.content,
    };

    let assignment =
        tags::assign_to_group(&system_id, tag_id, &dto, lang.as_ref(), db.inner(), &actor).await?;

    Ok(Json(assignment.into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rocket::{
        http::{Header, Status},
        local::asynchronous::Client,
    };
    use uuid::Uuid;

    #[rocket::get("/session-only")]
    fn session_only(_perms: &PermsEvaluator) {}

    #[sqlx::test]
    #[ignore = "requires DATABASE_URL pointing to a disposable PostgreSQL 15+ server"]
    async fn scoped_deletions_and_session_boundary(db: PgPool) {
        let secret = Uuid::new_v4();
        let token: Uuid = sqlx::query_scalar(
            "INSERT INTO api_tokens (system_id, description, secret)
             VALUES ('hive', 'test', $1) RETURNING id",
        )
        .bind(crate::services::api_tokens::hash_secret(secret))
        .fetch_one(&db)
        .await
        .unwrap();
        sqlx::raw_sql(
            "INSERT INTO groups VALUES
                ('parent','example.org','p','p','p','p'), ('child','example.org','c','c','c','c');
             INSERT INTO subgroups (parent_id,parent_domain,child_id,child_domain)
                VALUES ('parent','example.org','child','example.org');
             INSERT INTO direct_memberships (username,group_id,group_domain,\"from\",\"until\")
                VALUES ('member','child','example.org',CURRENT_DATE,CURRENT_DATE + 1);
             INSERT INTO tags VALUES ('hive','test-tag',false,true,true,'test');
             INSERT INTO tag_assignments (system_id,tag_id,group_id,group_domain,content)
                VALUES ('hive','test-tag','parent','example.org','test-content');",
        )
        .execute(&db)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO permission_assignments (api_token_id,system_id,perm_id,scope)
             VALUES ($1,'hive','manage-tags','hive'), ($1,'hive','manage-members','@example.org')",
        )
        .bind(token)
        .execute(&db)
        .await
        .unwrap();

        let client = Client::tracked(rocket::build().manage(db.clone()).mount(
            "/",
            rocket::routes![
                session_only,
                delete_tagged_member,
                delete_tagged_group_content
            ],
        ))
        .await
        .unwrap();
        let bearer = Header::new("Authorization", format!("Bearer {secret}"));
        assert_eq!(
            client
                .get("/session-only")
                .header(bearer.clone())
                .dispatch()
                .await
                .status(),
            Status::Unauthorized
        );
        for username in ["absent", "member"] {
            let path = format!("/group/example.org/parent/members/{username}");
            assert_eq!(
                client
                    .delete(path)
                    .header(bearer.clone())
                    .dispatch()
                    .await
                    .status(),
                Status::NotFound
            );
        }
        sqlx::query(
            "INSERT INTO direct_memberships (username,group_id,group_domain,\"from\",\"until\")
            VALUES ('member','parent','example.org',CURRENT_DATE,CURRENT_DATE + 1)",
        )
        .execute(&db)
        .await
        .unwrap();
        let conflict = client
            .delete("/group/example.org/parent/members/member")
            .header(bearer.clone())
            .dispatch()
            .await;
        assert_eq!(conflict.status(), Status::Conflict);
        assert_eq!(
            conflict.into_json::<serde_json::Value>().await.unwrap()["info"],
            serde_json::json!({"key": "group.membership.removal.conflict"})
        );
        let retained: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM direct_memberships WHERE username='member' AND group_id='parent')").fetch_one(&db).await.unwrap();
        assert!(retained);

        let path = "/group/example.org/parent/tag/test-tag/content/test-content";
        assert_eq!(
            client
                .delete(path)
                .header(bearer.clone())
                .dispatch()
                .await
                .status(),
            Status::Forbidden
        );
        sqlx::query("UPDATE permission_assignments SET perm_id='assign-tags' WHERE api_token_id=$1 AND perm_id='manage-tags'")
            .bind(token).execute(&db).await.unwrap();
        assert_eq!(
            client.delete(path).header(bearer).dispatch().await.status(),
            Status::Ok
        );
    }
}

// Should add an endpoint to remove tags without content

#[rocket::delete("/group/<group_domain>/<group_id>/tag/<tag_id>/content/<tag_content>")]
async fn delete_tagged_group_content(
    group_id: &str,
    group_domain: &str,
    tag_id: &str,
    tag_content: &str,
    consumer: ApiConsumer,
    db: &State<PgPool>,
) -> AppResult<()> {
    let system_id = consumer.system_id.clone();
    let perms = PermsEvaluator::for_api(consumer.clone(), db.inner().clone());
    require_group_tagged_for_system(group_id, group_domain, &consumer, db).await?;

    let min = HivePermission::AssignTags(SystemsScope::Id(system_id.clone()));
    perms.require(min).await?;

    let actor = Actor::Api(consumer);

    if tag_id == "external-email-user" {
        groups::details::require_authority(
            AuthorityInGroup::ManageMembers,
            group_id,
            group_domain,
            db.inner(),
            &perms,
            &actor,
        )
        .await?;
    }

    tags::unassign_with_content(
        group_id,
        group_domain,
        &system_id,
        tag_id,
        tag_content,
        db.inner(),
        &perms,
        &actor,
    )
    .await?;

    Ok(())
}

#[rocket::post("/group/<group_domain>/<group_id>/tag/external-email-user/content/<content>")]
async fn add_external_email(
    group_id: &str,
    group_domain: &str,
    content: &str,
    consumer: ApiConsumer,
    db: &State<PgPool>,
) -> AppResult<Json<TaggedGroup>> {
    let system_id = consumer.system_id.clone();
    let perms = PermsEvaluator::for_api(consumer.clone(), db.inner().clone());
    require_group_tagged_for_system(group_id, group_domain, &consumer, db).await?;
    let actor = Actor::Api(consumer);

    groups::details::require_authority(
        AuthorityInGroup::ManageMembers,
        group_id,
        group_domain,
        db.inner(),
        &perms,
        &actor,
    )
    .await?;

    perms
        .require(HivePermission::AssignTags(SystemsScope::Id(
            system_id.clone(),
        )))
        .await?;

    let dto = AssignTagToGroupDto {
        group: GroupRefDto {
            id: group_id,
            domain: group_domain,
        },
        content: Some(content.into()),
    };

    let assignment = tags::assign_to_group(
        &system_id,
        "external-email-user",
        &dto,
        None,
        db.inner(),
        &actor,
    )
    .await?;

    Ok(Json(assignment.into()))
}
