use serde_json::json;
use uuid::Uuid;

use crate::{
    dto::tags::{AssignTagDto, BulkTagGroupsDto},
    errors::{AppError, AppResult},
    guards::{perms::PermsEvaluator, user::User},
    models::{ActionKind, SimpleGroup, Tag, TagAssignment, TargetKind},
    perms::{HivePermission, SystemsScope},
    services::{audit_logs, tags},
};

pub async fn get_all_assignments<'x, X>(
    id: &str,
    domain: &str,
    db: X,
    perms: &PermsEvaluator,
) -> AppResult<Vec<TagAssignment>>
where
    X: sqlx::Executor<'x, Database = sqlx::Postgres>,
{
    // note that this only shows direct tag assignments
    let mut assignments: Vec<TagAssignment> = sqlx::query_as(
        "SELECT ta.*, ts.description
        FROM tag_assignments ta
        JOIN tags ts
            ON ta.system_id = ts.system_id
            AND ta.tag_id = ts.tag_id
        WHERE ta.group_id = $1
            AND ta.group_domain = $2
        ORDER BY system_id, tag_id, content",
    )
    .bind(id)
    .bind(domain)
    .fetch_all(db)
    .await?;

    for assignment in &mut assignments {
        let min = HivePermission::AssignTags(SystemsScope::Id(assignment.system_id.clone()));
        // query should be OK since perms are cached by perm_id
        assignment.can_manage = Some(perms.satisfies(min).await?);
    }

    Ok(assignments)
}

pub async fn get_all_assignable<'x, X>(perms: &PermsEvaluator, db: X) -> AppResult<Vec<Tag>>
where
    X: sqlx::Executor<'x, Database = sqlx::Postgres>,
{
    let systems_filter = get_systems_filter(perms).await?;

    let mut query = sqlx::QueryBuilder::new(
        "SELECT *
        FROM tags
        WHERE supports_groups",
    );

    if let Some(system_ids) = systems_filter {
        if system_ids.is_empty() {
            return Ok(vec![]);
        }

        query.push(" AND system_id = ANY(");
        query.push_bind(system_ids);
        query.push(")");
    }

    let permissions = query.build_query_as().fetch_all(db).await?;

    Ok(permissions)
}

async fn get_systems_filter(perms: &PermsEvaluator) -> AppResult<Option<Vec<String>>> {
    let hive_perms = perms
        .fetch_all_related(HivePermission::AssignTags(SystemsScope::Any))
        .await?;

    let mut systems_filter = vec![];
    for perm in hive_perms {
        if let HivePermission::AssignTags(scope) = perm {
            match scope {
                SystemsScope::Wildcard => return Ok(None),
                SystemsScope::Id(id) => systems_filter.push(id),
                SystemsScope::Any => unreachable!("? is not a real scope"),
            }
        }
    }

    Ok(Some(systems_filter))
}

pub async fn assign<'x, X>(
    group_id: &str,
    group_domain: &str,
    dto: &AssignTagDto<'_>,
    db: X,
    user: &User,
) -> AppResult<TagAssignment>
where
    X: sqlx::Acquire<'x, Database = sqlx::Postgres>,
{
    let mut txn = db.begin().await?;

    tags::assert_supported_assignment(
        dto.tag.system_id,
        dto.tag.tag_id,
        true,
        dto.content.is_some(),
        &mut *txn,
    )
    .await?;

    let assignment: TagAssignment = sqlx::query_as(
        "INSERT INTO tag_assignments (system_id, tag_id, content, group_id, group_domain)
        VALUES ($1, $2, $3, $4, $5)
        RETURNING
            *,
            (
                SELECT description
                FROM tags
                WHERE system_id = $1
                    AND tag_id = $2
            ) AS description,
            TRUE AS can_manage",
    )
    .bind(dto.tag.system_id)
    .bind(dto.tag.tag_id)
    .bind(dto.content)
    .bind(group_id)
    .bind(group_domain)
    .fetch_one(&mut *txn)
    .await
    .map_err(|e| {
        AppError::DuplicateTagAssignment(
            dto.tag.system_id.to_string(),
            dto.tag.tag_id.to_string(),
            dto.content.as_deref().map(ToString::to_string),
        )
        .if_unique_violation(e)
    })?;

    audit_logs::add_entry(
        ActionKind::Create,
        TargetKind::TagAssignment,
        assignment.key(),
        user.username(),
        json!({
            "new": {
                "entity_type": "group",
                "id": assignment.id,
                "group_id": group_id,
                "group_domain": group_domain,
                "content": assignment.content,
            }
        }),
        &mut *txn,
    )
    .await?;

    txn.commit().await?;

    Ok(assignment)
}

pub async fn bulk_assign<'x, X>(dto: &BulkTagGroupsDto<'_>, db: X, user: &User) -> AppResult<()>
where
    X: sqlx::Acquire<'x, Database = sqlx::Postgres>,
{
    let mut txn = db.begin().await?;

    tags::assert_supported_assignment(
        dto.tag.system_id,
        dto.tag.tag_id,
        true,
        false, // we currently don't support bulk-assigning tags with content
        &mut *txn,
    )
    .await?;

    for group in &dto.selected {
        let assignment_id: Option<Uuid> = sqlx::query_scalar(
            "INSERT INTO tag_assignments (system_id, tag_id, content, group_id, group_domain)
            VALUES ($1, $2, NULL, $3, $4)
            ON CONFLICT DO NOTHING
            RETURNING id",
        )
        .bind(dto.tag.system_id)
        .bind(dto.tag.tag_id)
        .bind(group.id)
        .bind(group.domain)
        .fetch_optional(&mut *txn)
        .await?;

        if let Some(assignment_id) = assignment_id {
            audit_logs::add_entry(
                ActionKind::Create,
                TargetKind::TagAssignment,
                dto.tag.key(),
                user.username(),
                json!({
                    "new": {
                        "entity_type": "group",
                        "id": assignment_id,
                        "group_id": group.id,
                        "group_domain": group.domain,
                        "content": None::<&str>,
                    }
                }),
                &mut *txn,
            )
            .await?;
        }
    }

    txn.commit().await?;

    Ok(())
}

pub async fn is_tagged_for_system<'x, X>(
    id: &str,
    domain: &str,
    system_id: &str,
    db: X,
) -> AppResult<bool>
where
    X: sqlx::Executor<'x, Database = sqlx::Postgres>,
{
    let result = sqlx::query_scalar(
        "SELECT COUNT(*) > 0
        FROM all_tag_assignments
        WHERE group_id = $1
            AND group_domain = $2
            AND system_id = $3",
    )
    .bind(id)
    .bind(domain)
    .bind(system_id)
    .fetch_one(db)
    .await?;

    Ok(result)
}

pub async fn list_tagged_for_system<'x, X>(system_id: &str, db: X) -> AppResult<Vec<SimpleGroup>>
where
    X: sqlx::Executor<'x, Database = sqlx::Postgres> + Copy,
{
    let result = sqlx::query_as(
        "SELECT DISTINCT gs.id, gs.domain, gs.name_sv, gs.name_en
        FROM groups gs
        JOIN all_tag_assignments ta
            ON gs.id = ta.group_id
                AND gs.domain = ta.group_domain
        WHERE ta.system_id = $1",
    )
    .bind(system_id)
    .fetch_all(db)
    .await?;

    Ok(result)
}

pub async fn is_tagged_with<'x, X>(
    group_id: &str,
    group_domain: &str,
    system_id: &str,
    tag_id: &str,
    db: X,
) -> AppResult<bool>
where
    X: sqlx::Executor<'x, Database = sqlx::Postgres>,
{
    let result = sqlx::query_scalar(
        "SELECT EXISTS (
            SELECT 1
            FROM all_tag_assignments
            WHERE group_id = $1
                AND group_domain = $2
                AND system_id = $3
                AND tag_id = $4
        )",
    )
    .bind(group_id)
    .bind(group_domain)
    .bind(system_id)
    .bind(tag_id)
    .fetch_one(db)
    .await?;

    Ok(result)
}

pub async fn list_tagged_content<'x, X>(
    group_id: &str,
    group_domain: &str,
    system_id: &str,
    tag_id: &str,
    db: X,
) -> AppResult<Vec<String>>
where
    X: sqlx::Acquire<'x, Database = sqlx::Postgres>,
{
    let mut txn = db.begin().await?;

    let has_content: Option<bool> = sqlx::query_scalar(
        "
        SELECT has_content 
        FROM tags 
        WHERE system_id = $1
            AND tag_id = $2",
    )
    .bind(system_id)
    .bind(tag_id)
    .fetch_optional(&mut *txn)
    .await?;

    match has_content {
        None => {
            return Err(AppError::NoSuchTag(
                system_id.to_string(),
                tag_id.to_string(),
            ));
        }
        Some(false) => {
            txn.commit().await?;
            return Ok(vec![]);
        }
        Some(true) => {}
    }

    let result = sqlx::query_scalar(
        "SELECT content
         FROM tag_assignments
         WHERE group_id = $1
            AND group_domain = $2
            AND system_id = $3
            AND tag_id = $4
            AND content IS NOT NULL
        ",
    )
    .bind(group_id)
    .bind(group_domain)
    .bind(system_id)
    .bind(tag_id)
    .fetch_all(&mut *txn)
    .await?;

    txn.commit().await?;

    Ok(result)
}
