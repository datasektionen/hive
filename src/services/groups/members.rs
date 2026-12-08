use std::collections::{HashMap, HashSet};

use chrono::{Datelike, Local, NaiveDate};
use log::*;
use serde_json::json;
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::{
    darkmode::DarkmodeClient,
    dto::{
        datetime::BrowserDateDto,
        groups::{AddMemberDto, AddSubgroupDto, EditMemberDto},
    },
    errors::{AppError, AppResult},
    guards::{actor::Actor, perms::PermsEvaluator, user::User},
    models::{ActionKind, GroupMember, Subgroup, TargetKind},
    perms::{HivePermission, UpperBoundScope},
    resolver::IdentityResolver,
    services::{audit_log_details_for_update, audit_logs, groups, tags, update_if_changed},
};

pub async fn get_one<'x, X>(membership_id: &Uuid, db: X) -> AppResult<Option<GroupMember>>
where
    X: sqlx::Executor<'x, Database = sqlx::Postgres>,
{
    let group = sqlx::query_as("SELECT * FROM direct_memberships WHERE id = $1")
        .bind(membership_id)
        .fetch_optional(db)
        .await?;

    Ok(group)
}

pub async fn require_one<'x, X>(membership_id: &Uuid, db: X) -> AppResult<GroupMember>
where
    X: sqlx::Executor<'x, Database = sqlx::Postgres>,
{
    get_one(membership_id, db)
        .await?
        .ok_or_else(|| AppError::NoSuchMembership(membership_id.to_string()))
}

pub async fn is_direct_member<'x, X>(
    username: &str,
    group_id: &str,
    group_domain: &str,
    db: X,
) -> AppResult<bool>
where
    X: sqlx::Executor<'x, Database = sqlx::Postgres>,
{
    let today = Local::now().date_naive();

    let result = sqlx::query_scalar(
        "SELECT COUNT(*) > 0
        FROM direct_memberships
        WHERE username = $1
            AND group_id = $2
            AND group_domain = $3
            AND \"from\" <= $4
            AND until >= $4",
    )
    .bind(username)
    .bind(group_id)
    .bind(group_domain)
    .bind(today)
    .fetch_one(db)
    .await?;

    Ok(result)
}

pub async fn get_direct_members<'x, X, D>(
    id: &str,
    domain: &str,
    with_future_members: bool,    // otherwise just current
    with_grace_period: Option<D>, // tolerance after end date (for past members)
    db: X,
    resolver: Option<&IdentityResolver>,
) -> AppResult<Vec<GroupMember>>
where
    NaiveDate: std::ops::Sub<D, Output = NaiveDate>,
    X: sqlx::Executor<'x, Database = sqlx::Postgres>,
{
    let today = Local::now().date_naive();

    let until = if let Some(days) = with_grace_period {
        today - days
    } else {
        today
    };

    let mut query = sqlx::QueryBuilder::new(
        "SELECT *
        FROM direct_memberships
        WHERE group_id = $1
        AND group_domain = $2
        AND until >= $3 ",
    );

    if with_future_members {
        query.push("ORDER BY (\"from\" <= $4) DESC, ");
    } else {
        query.push("AND \"from\" <= $4 ORDER BY ");
    }

    query.push("manager DESC, username, id");
    // ^ DESC makes true come first

    let mut members = query
        .build_query_as()
        .bind(id)
        .bind(domain)
        .bind(until)
        .bind(today)
        .fetch_all(db)
        .await?;

    populate_member_identities(&mut members, resolver, Some(today)).await?;

    Ok(members)
}

pub async fn get_all_members<'x, X>(
    id: &str,
    domain: &str,
    db: X,
    resolver: Option<&IdentityResolver>,
) -> AppResult<Vec<GroupMember>>
where
    X: sqlx::Executor<'x, Database = sqlx::Postgres>,
{
    let today = Local::now().date_naive();

    let mut members: Vec<GroupMember> = sqlx::query_as(
        "SELECT username,
            bool_or(manager) AS manager,
            min(\"from\") AS \"from\",
            max(\"until\") AS \"until\"
        FROM all_members_of($1, $2, $3)
        GROUP BY username
        ORDER BY manager DESC, username", // DESC makes true come first
    )
    .bind(id)
    .bind(domain)
    .bind(today)
    .fetch_all(db)
    .await?;

    populate_member_identities(&mut members, resolver, None).await?;

    Ok(members)
}

pub async fn get_managers<'x, X>(id: &str, domain: &str, db: X) -> AppResult<Vec<String>>
where
    X: sqlx::Executor<'x, Database = sqlx::Postgres>,
{
    let today = Local::now().date_naive();

    let managers = sqlx::query_scalar(
        "SELECT DISTINCT username
        FROM all_members_of($1, $2, $3)
        WHERE manager
        ORDER BY username",
    )
    .bind(id)
    .bind(domain)
    .bind(today)
    .fetch_all(db)
    .await?;

    Ok(managers)
}

pub async fn get_direct_subgroups<'x, X>(id: &str, domain: &str, db: X) -> AppResult<Vec<Subgroup>>
where
    X: sqlx::Executor<'x, Database = sqlx::Postgres>,
{
    let subgroups = sqlx::query_as(
        "SELECT gs.*, sg.manager
        FROM subgroups sg
        JOIN groups gs
            ON gs.id = sg.child_id
            AND gs.domain = sg.child_domain
        WHERE sg.parent_id = $1
        AND sg.parent_domain = $2
        ORDER BY sg.manager DESC, gs.id, gs.domain", // DESC makes true come first
    )
    .bind(id)
    .bind(domain)
    .fetch_all(db)
    .await?;

    Ok(subgroups)
}

pub async fn get_membership_group<'x, X>(
    membership_id: &Uuid,
    db: X,
) -> AppResult<Option<(String, String)>>
where
    X: sqlx::Executor<'x, Database = sqlx::Postgres>,
{
    let row = sqlx::query(
        "SELECT group_id, group_domain
        FROM direct_memberships
        WHERE id = $1",
    )
    .bind(membership_id)
    .fetch_optional(db)
    .await?;

    if let Some(row) = row {
        let id = row.try_get("group_id")?;
        let domain = row.try_get("group_domain")?;

        Ok(Some((id, domain)))
    } else {
        Ok(None)
    }
}

pub async fn add_subgroup<'v, 'x, X>(
    parent_id: &str,
    parent_domain: &str,
    dto: &AddSubgroupDto<'v>,
    db: X,
    user: &User,
) -> AppResult<()>
where
    X: sqlx::Acquire<'x, Database = sqlx::Postgres>,
{
    if parent_id == dto.child.id && parent_domain == dto.child.domain {
        // can't be a subgroup of itself
        return Err(AppError::InvalidSubgroup(
            parent_id.to_owned(),
            parent_domain.to_owned(),
        ));
    }

    let mut txn = db.begin().await?;

    let loop_detected = sqlx::query_scalar(
        "SELECT COUNT(*) > 0
        FROM all_subgroups_of($1, $2)
        WHERE child_id = $3
            AND child_domain = $4",
    )
    .bind(dto.child.id)
    .bind(dto.child.domain)
    .bind(parent_id)
    .bind(parent_domain)
    .fetch_one(&mut *txn)
    .await?;

    if loop_detected {
        return Err(AppError::InvalidSubgroup(
            dto.child.id.to_owned(),
            dto.child.domain.to_owned(),
        ));
    }

    sqlx::query(
        "INSERT INTO subgroups (parent_id, parent_domain, child_id, child_domain, manager)
        VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(parent_id)
    .bind(parent_domain)
    .bind(dto.child.id)
    .bind(dto.child.domain)
    .bind(dto.manager)
    .execute(&mut *txn)
    .await
    .map_err(|e| match e {
        sqlx::Error::Database(err) if err.is_unique_violation() => {
            AppError::DuplicateSubgroup(dto.child.id.to_string(), dto.child.domain.to_string())
        }
        sqlx::Error::Database(err) if err.is_foreign_key_violation() => {
            AppError::NoSuchGroup(dto.child.id.to_string(), dto.child.domain.to_string())
        }
        _ => e.into(),
    })?;

    audit_logs::add_entry(
        ActionKind::Create,
        TargetKind::Membership,
        format!("{}@{}", parent_id, parent_domain),
        user.username(),
        json!({
            "new": {
                "member_type": "subgroup",
                "child_id": dto.child.id,
                "child_domain": dto.child.domain,
                "manager": dto.manager,
            }
        }),
        &mut *txn,
    )
    .await?;

    txn.commit().await?;

    Ok(())
}

pub async fn remove_subgroup<'x, X>(
    parent_id: &str,
    parent_domain: &str,
    child_id: &str,
    child_domain: &str,
    db: X,
    user: &User,
) -> AppResult<()>
where
    X: sqlx::Acquire<'x, Database = sqlx::Postgres>,
{
    let mut txn = db.begin().await?;

    let manager: Option<bool> = sqlx::query_scalar(
        "DELETE FROM subgroups
        WHERE parent_id = $1
            AND parent_domain = $2
            AND child_id = $3
            AND child_domain = $4
        RETURNING manager",
    )
    .bind(parent_id)
    .bind(parent_domain)
    .bind(child_id)
    .bind(child_domain)
    .fetch_optional(&mut *txn)
    .await?;

    let Some(manager) = manager else {
        // child was not a (direct) subgroup of parent, so there's nothing to do
        // (just return without committing the transaction)
        return Ok(());
    };

    audit_logs::add_entry(
        ActionKind::Delete,
        TargetKind::Membership,
        format!("{}@{}", parent_id, parent_domain),
        user.username(),
        json!({
            "old": {
                "member_type": "subgroup",
                "child_id": child_id,
                "child_domain": child_domain,
                "manager": manager,
            }
        }),
        &mut *txn,
    )
    .await?;

    txn.commit().await?;

    Ok(())
}

pub async fn add_member<'v, 'x, X>(
    id: &str,
    domain: &str,
    dto: &AddMemberDto<'v>,
    db: X,
    resolver: Option<&IdentityResolver>,
    actor: &Actor,
) -> AppResult<GroupMember>
where
    X: sqlx::Acquire<'x, Database = sqlx::Postgres>,
{
    let mut txn = db.begin().await?;

    let redundant = sqlx::query_scalar(
        "SELECT COUNT(*) > 0
        FROM direct_memberships
        WHERE username = $1
            AND group_id = $2
            AND group_domain = $3
            AND \"from\" <= $4
            AND \"until\" >= $5
            AND manager >= $6",
    )
    .bind(dto.username)
    .bind(id)
    .bind(domain)
    .bind(&dto.from)
    .bind(&dto.until)
    .bind(dto.manager)
    .fetch_one(&mut *txn)
    .await?;

    if redundant {
        return Err(AppError::RedundantMembership(dto.username.to_string()));
    }

    let mut added: GroupMember = sqlx::query_as(
        "INSERT INTO direct_memberships(username, group_id, group_domain, \"from\", \"until\", \
         manager)
        VALUES ($1, $2, $3, $4, $5, $6)
        RETURNING *",
    )
    .bind(dto.username)
    .bind(id)
    .bind(domain)
    .bind(&dto.from)
    .bind(&dto.until)
    .bind(dto.manager)
    .fetch_one(&mut *txn)
    .await?;

    audit_logs::add_entry(
        ActionKind::Create,
        TargetKind::Membership,
        // FIXME: consider using added.id as target_id
        format!("{}@{}", id, domain),
        &actor.key(),
        json!({
            "new": {
                "member_type": "member",
                "id": added.id.as_ref().unwrap(),
                "username": dto.username,
                "from": dto.from,
                "until": dto.until,
                "manager": dto.manager,
            }
        }),
        &mut *txn,
    )
    .await?;

    txn.commit().await?;

    // design choice: a name resolution fail does not abort the transaction,
    // which (arguably) might make sense to allow management even when the
    // resolver is down / broken. this also means invalid usernames can still be
    // added to groups, even if they don't exist
    // (see also: commit fdf8908115b3726c8b8bc119b1b24fb25a2d9900)
    if let Some(resolver) = resolver {
        added.display_name = resolver.resolve_one(&added.username).await?;
    }

    Ok(added)
}

pub async fn update<'x, X>(
    membership_id: &Uuid,
    dto: &EditMemberDto,
    group_id: &str,
    group_domain: &str,
    db: X,
    user: &User,
) -> AppResult<()>
where
    X: sqlx::Acquire<'x, Database = sqlx::Postgres>,
{
    let mut txn = db.begin().await?;

    let old = require_one(membership_id, &mut *txn).await?;

    let redundant = sqlx::query_scalar(
        "SELECT COUNT(*) > 0
        FROM direct_memberships
        WHERE username = $1
            AND group_id = $2
            AND group_domain = $3
            AND \"from\" <= $4
            AND \"until\" >= $5
            AND manager >= $6
            AND id <> $7",
    )
    .bind(&old.username)
    .bind(group_id)
    .bind(group_domain)
    .bind(&dto.from)
    .bind(&dto.until)
    .bind(old.manager)
    .bind(membership_id)
    .fetch_one(&mut *txn)
    .await?;

    if redundant {
        return Err(AppError::RedundantMembership(old.username.to_string()));
    }

    let old = EditMemberDto {
        from: BrowserDateDto(old.from),
        until: BrowserDateDto(old.until),
    };

    let mut query = sqlx::QueryBuilder::new("UPDATE direct_memberships SET");
    let mut changed = HashMap::new();

    update_if_changed!(changed, query, from, old, dto);
    update_if_changed!(changed, query, until, old, dto);

    if !changed.is_empty() {
        query
            .push(" WHERE id = ")
            .push_bind(membership_id)
            .build()
            .execute(&mut *txn)
            .await?;

        audit_logs::add_entry(
            ActionKind::Update,
            TargetKind::Membership,
            // FIXME: consider using membership_id as target_id
            format!("{}@{}", group_id, group_domain),
            user.username(),
            audit_log_details_for_update!(changed),
            &mut *txn,
        )
        .await?;

        txn.commit().await?;
    }

    Ok(())
}

// membership_id is enough, but group id/domain is good just to double-check
pub async fn remove_member<'x, X>(
    membership_id: &Uuid,
    group_id: &str,
    group_domain: &str,
    db: X,
    actor: &Actor,
) -> AppResult<()>
where
    X: sqlx::Acquire<'x, Database = sqlx::Postgres>,
{
    remove_direct_members(
        group_id,
        group_domain,
        db,
        actor,
        MembershipSelector::Id(membership_id),
    )
    .await?;

    Ok(())
}

pub async fn remove_members_by_username<'x, X>(
    username: &str,
    group_id: &str,
    group_domain: &str,
    db: X,
    actor: &Actor,
) -> AppResult<()>
where
    X: sqlx::Acquire<'x, Database = sqlx::Postgres>,
{
    let removed = remove_direct_members(
        group_id,
        group_domain,
        db,
        actor,
        MembershipSelector::Username(username),
    )
    .await?;

    if removed.is_empty() {
        return Err(AppError::NoSuchMembership(username.to_owned()));
    }

    Ok(())
}

enum MembershipSelector<'a> {
    Id(&'a Uuid),
    Username(&'a str),
}

async fn remove_direct_members<'x, X>(
    group_id: &str,
    group_domain: &str,
    db: X,
    actor: &Actor,
    selector: MembershipSelector<'_>,
) -> AppResult<Vec<GroupMember>>
where
    X: sqlx::Acquire<'x, Database = sqlx::Postgres>,
{
    let today = Local::now().date_naive();

    let mut txn = db.begin().await?;

    let mut query = sqlx::QueryBuilder::new(
        "DELETE FROM direct_memberships
        WHERE group_id = ",
    );
    query.push_bind(group_id).push(" AND group_domain = ");
    query.push_bind(group_domain);

    let username = match &selector {
        MembershipSelector::Id(_) => None,
        MembershipSelector::Username(username) => Some(*username),
    };

    match &selector {
        MembershipSelector::Id(id) => {
            query.push(" AND id = ");
            query.push_bind(*id);
        }
        MembershipSelector::Username(username) => {
            query.push(" AND username = ");
            query.push_bind(*username);
        }
    }

    query.push(" RETURNING *");

    let members: Vec<GroupMember> = query.build_query_as().fetch_all(&mut *txn).await?;

    if members.is_empty() {
        txn.commit().await?;
        return Ok(members);
    }

    if let Some(username) = username {
        let has_inherited_membership = sqlx::query_scalar(
            "SELECT EXISTS (
                SELECT 1
                FROM all_subgroups_of($1, $2) subgroup
                JOIN direct_memberships membership
                    ON membership.group_id = subgroup.child_id
                    AND membership.group_domain = subgroup.child_domain
                WHERE membership.username = $3
                    AND membership.\"until\" >= $4
            )",
        )
        .bind(group_id)
        .bind(group_domain)
        .bind(username)
        .bind(today)
        .fetch_one(&mut *txn)
        .await?;

        if has_inherited_membership {
            return Err(AppError::MembershipRemovalConflict);
        }
    }

    // ideally we would do this here instead of a separate query in the route
    // handler, but it doesn't work because &mut *txn is not Copy as required
    // let group = GroupRef::from_row(&row)?;
    // super::details::require_authority(...)

    let last_root_member =
        sqlx::query_scalar("SELECT COUNT(*) = 0 FROM all_members_of($1, $2, $3)")
            .bind(crate::HIVE_ROOT_GROUP_ID)
            .bind(crate::HIVE_INTERNAL_DOMAIN)
            .bind(today)
            .fetch_one(&mut *txn)
            .await?;

    if last_root_member {
        // cannot remove our last administrator
        // (note that this sadly doesn't prevent that their membership naturally
        // expires and we end up with no administrators anyway)
        warn!(
            "Disallowing last administrator removal from {}",
            actor.key()
        );
        return Err(AppError::SelfPreservation);
    };

    for member in &members {
        audit_logs::add_entry(
            ActionKind::Delete,
            TargetKind::Membership,
            format!("{}@{}", group_id, group_domain),
            &actor.key(),
            json!({
                "old": {
                    "member_type": "member",
                    "id": member.id,
                    "username": member.username,
                    "from": member.from,
                    "until": member.until,
                    "manager": member.manager,
                }
            }),
            &mut *txn,
        )
        .await?;
    }

    txn.commit().await?;

    Ok(members)
}

// Returns true if `until` time is allowed based on the appointment bounds
// constraints
pub async fn check_appointment_bounds<'x, X>(
    until: &NaiveDate,
    id: &str,
    domain: &str,
    perms: &PermsEvaluator,
    db: X,
) -> AppResult<bool>
where
    X: sqlx::Acquire<'x, Database = sqlx::Postgres>,
{
    let mut txn = db.begin().await?;

    let exempt = groups::tags::is_tagged_with(
        id,
        domain,
        crate::HIVE_SYSTEM_ID,
        "appointment-bounds-exemption",
        &mut *txn,
    )
    .await?;

    txn.commit().await?;

    if exempt {
        return Ok(true);
    }

    // the default limit for membership upper bound is either 31/Dec of the current
    // year or 30/Jun of the following year, whichever is closer but more
    // than 6 months away
    let today = Local::now().date_naive();
    let limit = if today < NaiveDate::from_ymd_opt(today.year(), 6, 30).unwrap() {
        NaiveDate::from_ymd_opt(today.year(), 12, 31).unwrap()
    } else {
        NaiveDate::from_ymd_opt(today.year() + 1, 6, 30).unwrap()
    };

    if *until <= limit {
        return Ok(true);
    }

    // outside of base case, so need special permission

    let years_diff = until.year() - today.year();
    let months_diff = until.month() as i32 - today.month() as i32;
    let mut total_months = years_diff * 12 + months_diff;
    if until.day() > today.day() {
        total_months += 1; // adjust rounding up
    }
    let total_months = total_months.clamp(0, u8::MAX as _) as u8;

    let min = HivePermission::LongTermAppointment(UpperBoundScope::UpTo(total_months));

    perms.satisfies(min).await
}

pub async fn conditional_bootstrap<'x, X>(username: &str, db: X) -> AppResult<bool>
where
    X: sqlx::Acquire<'x, Database = sqlx::Postgres>,
{
    // add user to root group iff it currently has no members

    let today = Local::now().date_naive();

    let mut txn = db.begin().await?;

    // not using `all_members_of` because we're fine with empty subgroups, so as
    // to support the case where someone (non-root) has permissions to manage
    // one of root's subgroups, in which case a bootstrap should not be
    // triggered
    let has_members = sqlx::query_scalar(
        "SELECT
            EXISTS (
                SELECT 1
                FROM direct_memberships
                WHERE
                    group_id = $1
                    AND group_domain = $2
                    AND $3 BETWEEN \"from\" AND until
            )
            OR
            EXISTS (
                SELECT 1
                FROM subgroups
                WHERE
                    parent_id = $1
                    AND parent_domain = $2
            )
        AS has_members",
    )
    .bind(crate::HIVE_ROOT_GROUP_ID)
    .bind(crate::HIVE_INTERNAL_DOMAIN)
    .bind(today)
    .fetch_one(&mut *txn)
    .await?;

    if has_members {
        // nothing to do
        return Ok(false);
    }

    let expiration = today
        .checked_add_months(chrono::Months::new(12 * 1000))
        .expect(
            r#"Bootstrapping is not supported after Friday, December 31st, 261143.

            However, Hive has already been in use for 259118 years at this point,
            so you might want to consider migrating to a newer system..."#,
        );

    sqlx::query(
        "INSERT INTO direct_memberships
        (username, group_id, group_domain, \"from\", until, manager)
        VALUES ($1, $2, $3, $4, $5, true)",
    )
    .bind(username)
    .bind(crate::HIVE_ROOT_GROUP_ID)
    .bind(crate::HIVE_INTERNAL_DOMAIN)
    .bind(today)
    .bind(expiration)
    .execute(&mut *txn)
    .await?;

    warn!("Bootstrapped user {username} as Hive root until {expiration}");

    txn.commit().await?;

    Ok(true)
}

async fn populate_member_identities(
    members: &mut [GroupMember],
    resolver: Option<&IdentityResolver>,
    today: Option<NaiveDate>,
) -> AppResult<()> {
    if let Some(resolver) = resolver {
        resolver
            .populate_identities(
                members,
                |member| &member.username,
                |member, name| member.display_name = Some(name),
                |member, email| member.email = Some(email),
            )
            .await?;

        // need to re-sort by label
        members.sort_unstable_by_key(|member| {
            (
                today.map(|today| member.from > today),
                // ^ false comes first (current member)
                // (if today is not set, None for all elements, aka ignore)
                !member.manager,               // false comes first (manager)
                member.display_name.is_none(), // false comes first (known name)
                member.display_name.clone(),
                member.username.clone(),
                member.id,
            )
        });
    }

    Ok(())
}

pub async fn get_hidden_members(
    darkmode: &Option<DarkmodeClient>,
    db: &PgPool,
) -> AppResult<HashSet<String>> {
    if let Some(darkmode) = darkmode.as_ref()
        && darkmode.get_state()
    {
        let groups: Vec<_> =
            tags::list_group_assignments("hive", "darkmode", None, None, db, None, false)
                .await?
                .into_iter()
                .filter_map(|tag| {
                    if let Some(group_id) = tag.group_id
                        && let Some(group_domain) = tag.group_domain
                    {
                        Some((group_id, group_domain))
                    } else {
                        None
                    }
                })
                .collect();

        let mut users = HashSet::new();

        for (id, domain) in groups {
            let members: Vec<_> = groups::members::get_all_members(&id, &domain, db, None)
                .await?
                .into_iter()
                .map(|member| member.username)
                .collect();

            users.extend(members);
        }

        Ok(users)
    } else {
        Ok(HashSet::new())
    }
}
