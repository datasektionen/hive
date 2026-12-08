use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{errors::AppError, guards::lang::Language, services::groups::AuthorityInGroup};

#[derive(Serialize, Deserialize)]
#[serde(tag = "key", content = "context")]
enum InnerAppErrorDto {
    #[serde(rename = "db")]
    DbError,
    #[serde(rename = "pipeline")]
    PipelineError, // anything related to handling requests/responses (500)
    #[serde(rename = "self-preservation")]
    SelfPreservation,

    #[serde(rename = "forbidden")]
    NotAllowed,
    #[serde(rename = "group.forbidden")]
    InsufficientAuthorityInGroup { min: AuthorityInGroup },
    #[serde(rename = "auth.login.flow.expired")]
    AuthenticationFlowExpired,

    #[serde(rename = "system.unknown")]
    NoSuchSystem { id: String },
    #[serde(rename = "system.id.duplicate")]
    DuplicateSystemId { id: String },

    #[serde(rename = "api-token.unknown")]
    NoSuchApiToken { id: Uuid },
    #[serde(rename = "api-token.description.ambiguous-in-system")]
    AmbiguousApiToken { description: String },

    #[serde(rename = "permission.unknown")]
    NoSuchPermission { system_id: String, perm_id: String },
    #[serde(rename = "permission.id.duplicate-in-system")]
    DuplicatePermissionId { id: String },
    #[serde(rename = "permission.assignment.duplicate")]
    DuplicatePermissionAssignment {
        system_id: String,
        perm_id: String,
        scope: Option<String>,
    },
    #[serde(rename = "permission.assignment.scope.missing")]
    MissingPermissionScope { system_id: String, perm_id: String },
    #[serde(rename = "permission.assignment.scope.extraneous")]
    ExtraneousPermissionScope { system_id: String, perm_id: String },

    #[serde(rename = "tag.unknown")]
    NoSuchTag { system_id: String, tag_id: String },
    #[serde(rename = "tag.id.duplicate-in-system")]
    DuplicateTagId { id: String },
    #[serde(rename = "tag.assignment.duplicate")]
    DuplicateTagAssignment {
        system_id: String,
        tag_id: String,
        content: Option<String>,
    },
    #[serde(rename = "tag.assignment.unsupported")]
    UnsupportedTagAssignment { system_id: String, tag_id: String },
    #[serde(rename = "tag.assignment.content.missing")]
    MissingTagContent { system_id: String, tag_id: String },
    #[serde(rename = "tag.assignment.content.extraneous")]
    ExtraneousTagContent { system_id: String, tag_id: String },
    #[serde(rename = "tag.add.subtag.invalid")]
    InvalidSubtag {
        child_system_id: String,
        child_tag_id: String,
    },
    #[serde(rename = "tag.add.subtag.duplicate")]
    DuplicateSubtag {
        child_system_id: String,
        child_tag_id: String,
    },

    #[serde(rename = "group.unknown")]
    NoSuchGroup { id: String, domain: String },
    #[serde(rename = "group.key.duplicate")]
    DuplicateGroupId { id: String, domain: String },
    #[serde(rename = "group.add.subgroup.invalid")]
    InvalidSubgroup {
        child_id: String,
        child_domain: String,
    },
    #[serde(rename = "group.add.subgroup.duplicate")]
    DuplicateSubgroup {
        child_id: String,
        child_domain: String,
    },
    #[serde(rename = "group.add.membership.redundant")]
    RedundantMembership { username: String },
    #[serde(rename = "group.membership.removal.conflict")]
    MembershipRemovalConflict,
    #[serde(rename = "group.membership.input.invalid")]
    InvalidMembershipInput,

    #[serde(rename = "membership.unknown")]
    NoSuchMembership { id: String },
}

impl From<AppError> for InnerAppErrorDto {
    fn from(err: AppError) -> Self {
        match err {
            AppError::DbError(..) => Self::DbError,
            AppError::QueryBuildError(..) => Self::PipelineError,
            AppError::RenderError(..) => Self::PipelineError,
            AppError::OidcAuthenticationError(..) => Self::PipelineError,
            AppError::StateSerializationError(..) => Self::PipelineError,
            AppError::StateDeserializationError(..) => Self::PipelineError,
            AppError::IdentityResolutionError(..) => Self::PipelineError,
            AppError::DarkmodeError(..) => Self::PipelineError,
            AppError::MissingIdentityResolver => Self::PipelineError,
            AppError::ErrorDecodeFailure => Self::PipelineError,
            AppError::NotAllowed(..) => Self::NotAllowed,
            AppError::InsufficientAuthorityInGroup(min) => {
                Self::InsufficientAuthorityInGroup { min }
            }
            AppError::AuthenticationFlowExpired => Self::AuthenticationFlowExpired,
            AppError::SelfPreservation => Self::SelfPreservation,
            AppError::NoSuchSystem(id) => Self::NoSuchSystem { id },
            AppError::DuplicateSystemId(id) => Self::DuplicateSystemId { id },
            AppError::NoSuchApiToken(id) => Self::NoSuchApiToken { id },
            AppError::AmbiguousApiToken(description) => Self::AmbiguousApiToken { description },
            AppError::NoSuchPermission(system_id, perm_id) => {
                Self::NoSuchPermission { system_id, perm_id }
            }
            AppError::DuplicatePermissionId(id) => Self::DuplicatePermissionId { id },
            AppError::DuplicatePermissionAssignment(system_id, perm_id, scope) => {
                Self::DuplicatePermissionAssignment {
                    system_id,
                    perm_id,
                    scope,
                }
            }
            AppError::MissingPermissionScope(system_id, perm_id) => {
                Self::MissingPermissionScope { system_id, perm_id }
            }
            AppError::ExtraneousPermissionScope(system_id, perm_id) => {
                Self::ExtraneousPermissionScope { system_id, perm_id }
            }
            AppError::NoSuchTag(system_id, tag_id) => Self::NoSuchTag { system_id, tag_id },
            AppError::DuplicateTagId(id) => Self::DuplicateTagId { id },
            AppError::DuplicateTagAssignment(system_id, tag_id, content) => {
                Self::DuplicateTagAssignment {
                    system_id,
                    tag_id,
                    content,
                }
            }
            AppError::UnsupportedTagAssignment(system_id, tag_id) => {
                Self::UnsupportedTagAssignment { system_id, tag_id }
            }
            AppError::MissingTagContent(system_id, tag_id) => {
                Self::MissingTagContent { system_id, tag_id }
            }
            AppError::ExtraneousTagContent(system_id, tag_id) => {
                Self::ExtraneousTagContent { system_id, tag_id }
            }
            AppError::InvalidSubtag(child_system_id, child_tag_id) => Self::InvalidSubtag {
                child_system_id,
                child_tag_id,
            },
            AppError::DuplicateSubtag(child_system_id, child_tag_id) => Self::DuplicateSubtag {
                child_system_id,
                child_tag_id,
            },
            AppError::NoSuchGroup(id, domain) => Self::NoSuchGroup { id, domain },
            AppError::DuplicateGroupId(id, domain) => Self::DuplicateGroupId { id, domain },
            AppError::InvalidSubgroup(id, domain) => Self::InvalidSubgroup {
                child_id: id,
                child_domain: domain,
            },
            AppError::DuplicateSubgroup(id, domain) => Self::DuplicateSubgroup {
                child_id: id,
                child_domain: domain,
            },
            AppError::RedundantMembership(username) => Self::RedundantMembership { username },
            AppError::MembershipRemovalConflict => Self::MembershipRemovalConflict,
            AppError::InvalidMembershipInput => Self::InvalidMembershipInput,

            AppError::NoSuchMembership(id) => Self::NoSuchMembership { id },
        }
    }
}

// this should probably be in locales/ with all other translations, but
// rust-i18n doesn't support passing arbitrary enum variant struct fields
// that well, and this way we get exhaustiveness-check for free
// (adding a new error type and forgetting to translate throws an error
// at compile-time, which would not happen via rust-i18n)
impl InnerAppErrorDto {
    fn title(&self, lang: &Language) -> &'static str {
        match (self, lang) {
            (Self::DbError, Language::English) => "Database Error",
            (Self::DbError, Language::Swedish) => "Databasfel",
            (Self::PipelineError, Language::English) => "Pipeline Error",
            (Self::PipelineError, Language::Swedish) => "Rörledningsfel",
            (Self::SelfPreservation, Language::English) => "Self-Preservation Fault",
            (Self::SelfPreservation, Language::Swedish) => "Självbevarelsedriftsfel",
            (Self::NotAllowed, Language::English) => "Not Allowed",
            (Self::NotAllowed, Language::Swedish) => "Inte tillåtet",
            (Self::InsufficientAuthorityInGroup { .. }, Language::English) => {
                "Insufficient Authority in Group"
            }
            (Self::InsufficientAuthorityInGroup { .. }, Language::Swedish) => {
                "Otillräcklig auktoritet i gruppen"
            }
            (Self::AuthenticationFlowExpired, Language::English) => "Authentication Flow Expired",
            (Self::AuthenticationFlowExpired, Language::Swedish) => {
                "Autentiseringsflöde har löpt ut"
            }
            (Self::NoSuchSystem { .. }, Language::English) => "Unknown System",
            (Self::NoSuchSystem { .. }, Language::Swedish) => "Okänt system",
            (Self::DuplicateSystemId { .. }, Language::English) => "Duplicate System ID",
            (Self::DuplicateSystemId { .. }, Language::Swedish) => "Duplicerat system-ID",
            (Self::NoSuchApiToken { .. }, Language::English) => "Unknown API Token",
            (Self::NoSuchApiToken { .. }, Language::Swedish) => "Okänt API-token",
            (Self::AmbiguousApiToken { .. }, Language::English) => {
                "Ambiguous API Token Description"
            }
            (Self::AmbiguousApiToken { .. }, Language::Swedish) => "Tvetydig API-token beskrivning",
            (Self::NoSuchPermission { .. }, Language::English) => "Unknown Permission",
            (Self::NoSuchPermission { .. }, Language::Swedish) => "Okänt behörighet",
            (Self::DuplicatePermissionId { .. }, Language::English) => "Duplicate Permission ID",
            (Self::DuplicatePermissionId { .. }, Language::Swedish) => "Duplicerat behörighet-ID",
            (Self::DuplicatePermissionAssignment { .. }, Language::English) => {
                "Duplicate Permission Assignment"
            }
            (Self::DuplicatePermissionAssignment { .. }, Language::Swedish) => {
                "Duplicerat behörighetstilldelning"
            }
            (Self::MissingPermissionScope { .. }, Language::English) => "Missing Permission Scope",
            (Self::MissingPermissionScope { .. }, Language::Swedish) => "Behörighetsgräns saknas",
            (Self::ExtraneousPermissionScope { .. }, Language::English) => {
                "Extraneous Permission Scope"
            }
            (Self::ExtraneousPermissionScope { .. }, Language::Swedish) => {
                "Vederlagsfri behörighetsgräns"
            }
            (Self::NoSuchTag { .. }, Language::English) => "Unknown Tag",
            (Self::NoSuchTag { .. }, Language::Swedish) => "Okänt tagg",
            (Self::DuplicateTagId { .. }, Language::English) => "Duplicate Tag ID",
            (Self::DuplicateTagId { .. }, Language::Swedish) => "Duplicerat tagg-ID",
            (Self::DuplicateTagAssignment { .. }, Language::English) => "Duplicate Tag Assignment",
            (Self::DuplicateTagAssignment { .. }, Language::Swedish) => {
                "Duplicerat tagg-tilldelning"
            }
            (Self::UnsupportedTagAssignment { .. }, Language::English) => {
                "Unsupported Tag Assignment"
            }
            (Self::UnsupportedTagAssignment { .. }, Language::Swedish) => {
                "Tagg-tilldelning stöds inte"
            }
            (Self::MissingTagContent { .. }, Language::English) => "Missing Tag Content",
            (Self::MissingTagContent { .. }, Language::Swedish) => "Taggsinnehåll saknas",
            (Self::ExtraneousTagContent { .. }, Language::English) => "Extraneous Tag Content",
            (Self::ExtraneousTagContent { .. }, Language::Swedish) => "Vederlagsfri taggsinnehåll",
            (Self::InvalidSubtag { .. }, Language::English) => "Invalid Subtag",
            (Self::InvalidSubtag { .. }, Language::Swedish) => "Ogiltig subtagg",
            (Self::DuplicateSubtag { .. }, Language::English) => "Duplicate Subtag",
            (Self::DuplicateSubtag { .. }, Language::Swedish) => "Duplicerat subtagg",
            (Self::NoSuchGroup { .. }, Language::English) => "Unknown Group",
            (Self::NoSuchGroup { .. }, Language::Swedish) => "Okänt grupp",
            (Self::DuplicateGroupId { .. }, Language::English) => "Duplicate Group Key",
            (Self::DuplicateGroupId { .. }, Language::Swedish) => "Duplicerat gruppnyckel",
            (Self::InvalidSubgroup { .. }, Language::English) => "Invalid Subgroup",
            (Self::InvalidSubgroup { .. }, Language::Swedish) => "Ogiltig undergrupp",
            (Self::DuplicateSubgroup { .. }, Language::English) => "Duplicate Subgroup",
            (Self::DuplicateSubgroup { .. }, Language::Swedish) => "Duplicerat undergrupp",
            (Self::RedundantMembership { .. }, Language::English) => "Redundant Membership",
            (Self::RedundantMembership { .. }, Language::Swedish) => "Överflödigt medlemskap",
            (Self::MembershipRemovalConflict, Language::English) => "Membership Removal Conflict",
            (Self::MembershipRemovalConflict, Language::Swedish) => {
                "Medlemskapet kan inte tas bort"
            }
            (Self::InvalidMembershipInput, Language::English) => "Invalid Membership Input",
            (Self::InvalidMembershipInput, Language::Swedish) => "Ogiltig medlemskapsinformation",
            (Self::NoSuchMembership { .. }, Language::English) => "Unknown Membership",
            (Self::NoSuchMembership { .. }, Language::Swedish) => "Okänt medlemskap",
        }
    }

    fn description(&self, lang: &Language) -> String {
        match (self, lang) {
            (Self::DbError, Language::English) => "An error occurred when querying the database. \
                                                   Please try again later, or contact an \
                                                   administrator if the issue persists."
                .to_owned(),
            (Self::DbError, Language::Swedish) => "Ett fel uppstod vid förfrågan till databasen. \
                                                   Försök igen senare eller kontakta en \
                                                   administratör om problemet kvarstår."
                .to_owned(),
            (Self::PipelineError, Language::English) => {
                "An error occurred while processing your request. Please try again later, or \
                 contact an administrator if the issue persists."
                    .to_owned()
            }
            (Self::PipelineError, Language::Swedish) => {
                "Ett fel uppstod vid hantering av din begäran. Försök igen senare eller kontakta \
                 en administratör om problemet kvarstår."
                    .to_owned()
            }
            (Self::SelfPreservation, Language::English) => {
                "Your action was automatically disallowed because it would compromise the system's \
                 integrity. This incident will be reported."
                    .to_owned()
            }
            (Self::SelfPreservation, Language::Swedish) => {
                "Din åtgärd avvisades automatiskt eftersom den äventyrar systemets integritet. \
                 Denna händelse kommer att rapporteras."
                    .to_owned()
            }
            (Self::NotAllowed, Language::English) => {
                "You lack the necessary permissions to perform this action.".to_owned()
            }
            (Self::NotAllowed, Language::Swedish) => {
                "Du har inte de nödvändiga behörigheterna för att utföra denna åtgärd.".to_owned()
            }
            (Self::InsufficientAuthorityInGroup { min }, Language::English) => format!(
                "You lack the necessary authority in the relevant group to perform this action. \
                 {} is required for access to be granted.",
                match min {
                    AuthorityInGroup::FullyAuthorized => "Full authority",
                    AuthorityInGroup::ManageMembers => "Member management authority",
                    AuthorityInGroup::View => "Read authority",
                    AuthorityInGroup::None => "Nothing", // in theory, shouldn't happen
                }
            ),
            (Self::InsufficientAuthorityInGroup { min }, Language::Swedish) => format!(
                "Du saknar den nödvändiga befogenheten i den berörda gruppen för att utföra denna \
                 åtgärd. {} krävs för att få åtkomst.",
                match min {
                    AuthorityInGroup::FullyAuthorized => "Fullständig befogenhet",
                    AuthorityInGroup::ManageMembers => "Befogenhet att hantera medlemmar",
                    AuthorityInGroup::View => "Läsa befogenhet",
                    AuthorityInGroup::None => "Ingenting", // in theory, shouldn't happen
                }
            ),
            (Self::AuthenticationFlowExpired, Language::English) => {
                "Too much time has passed since you started this login attempt and it can no \
                 longer be completed. Please try again."
                    .to_owned()
            }
            (Self::AuthenticationFlowExpired, Language::Swedish) => {
                "Det har gått för lång tid sedan du startade detta inloggningsförsök och det kan \
                 inte längre slutföras. Försök igen."
                    .to_owned()
            }
            (Self::NoSuchSystem { id }, Language::English) => {
                format!("Could not find any system with ID \"{id}\".")
            }
            (Self::NoSuchSystem { id }, Language::Swedish) => {
                format!("Kunde inte hitta något system med ID \"{id}\".")
            }
            (Self::DuplicateSystemId { id }, Language::English) => {
                format!("ID \"{id}\" is already in use by another system.")
            }
            (Self::DuplicateSystemId { id }, Language::Swedish) => {
                format!("ID \"{id}\" används redan av ett annat system.")
            }
            (Self::NoSuchApiToken { id }, Language::English) => {
                format!("Could not find any API token with ID \"{id}\".")
            }
            (Self::NoSuchApiToken { id }, Language::Swedish) => {
                format!("Kunde inte hitta något API-token med ID \"{id}\".")
            }
            (Self::AmbiguousApiToken { description }, Language::English) => {
                format!(
                    "Description \"{description}\" is ambiguous because it is already in use by \
                     another API token for the same system."
                )
            }
            (Self::AmbiguousApiToken { description }, Language::Swedish) => format!(
                "Beskrivning \"{description}\" är tvetydig eftersom den redan används av ett \
                 annat API-token för samma system."
            ),
            (Self::NoSuchPermission { system_id, perm_id }, Language::English) => {
                format!("Could not find any permission with key \"${system_id}:{perm_id}\".")
            }
            (Self::NoSuchPermission { system_id, perm_id }, Language::Swedish) => {
                format!("Kunde inte hitta någon behörighet med nyckel \"${system_id}:{perm_id}\".")
            }
            (Self::DuplicatePermissionId { id }, Language::English) => format!(
                "ID \"{id}\" is already in use by another permission associated with the same \
                 system."
            ),
            (Self::DuplicatePermissionId { id }, Language::Swedish) => format!(
                "ID \"{id}\" används redan av ett annan behörighet som är kopplad till samma \
                 system."
            ),
            (
                Self::DuplicatePermissionAssignment {
                    system_id,
                    perm_id,
                    scope,
                },
                Language::English,
            ) => {
                format!(
                    "Permission \"{}\" is already assigned to this entity.",
                    if let Some(scope) = scope {
                        format!("${system_id}:{perm_id}:{scope}")
                    } else {
                        format!("${system_id}:{perm_id}")
                    }
                )
            }
            (
                Self::DuplicatePermissionAssignment {
                    system_id,
                    perm_id,
                    scope,
                },
                Language::Swedish,
            ) => {
                format!(
                    "Behörighet \"{}\" har redan tilldelats den här entiteten.",
                    if let Some(scope) = scope {
                        format!("${system_id}:{perm_id}:{scope}")
                    } else {
                        format!("${system_id}:{perm_id}")
                    }
                )
            }
            (Self::MissingPermissionScope { system_id, perm_id }, Language::English) => {
                format!(
                    "Permission with key \"${system_id}:{perm_id}\" requires a concrete scope to \
                     be specified on assignment."
                )
            }
            (Self::MissingPermissionScope { system_id, perm_id }, Language::Swedish) => {
                format!(
                    "Behörighet med nyckel \"${system_id}:{perm_id}\" kräver att en konkret gräns \
                     anges vid tilldelning."
                )
            }
            (Self::ExtraneousPermissionScope { system_id, perm_id }, Language::English) => {
                format!(
                    "Permission with key \"${system_id}:{perm_id}\" does not support being \
                     limited to a concrete scope on assignment."
                )
            }
            (Self::ExtraneousPermissionScope { system_id, perm_id }, Language::Swedish) => {
                format!(
                    "Behörighet med nyckel \"${system_id}:{perm_id}\" stöder inte att begränsas \
                     till en konkret gräns vid tilldelning."
                )
            }
            (Self::NoSuchTag { system_id, tag_id }, Language::English) => {
                format!("Could not find any tag with key \"#{system_id}:{tag_id}\".")
            }
            (Self::NoSuchTag { system_id, tag_id }, Language::Swedish) => {
                format!("Kunde inte hitta någon tagg med nyckel \"#{system_id}:{tag_id}\".")
            }
            (Self::DuplicateTagId { id }, Language::English) => format!(
                "ID \"{id}\" is already in use by another tag associated with the same system."
            ),
            (Self::DuplicateTagId { id }, Language::Swedish) => format!(
                "ID \"{id}\" används redan av ett annan tagg som är kopplad till samma system."
            ),
            (
                Self::DuplicateTagAssignment {
                    system_id,
                    tag_id,
                    content,
                },
                Language::English,
            ) => {
                format!(
                    "Tag \"{}\" is already assigned to this entity.",
                    if let Some(content) = content {
                        format!("#{system_id}:{tag_id}:{content}")
                    } else {
                        format!("#{system_id}:{tag_id}")
                    }
                )
            }
            (
                Self::DuplicateTagAssignment {
                    system_id,
                    tag_id,
                    content,
                },
                Language::Swedish,
            ) => {
                format!(
                    "Tagg \"{}\" har redan tilldelats den här entiteten.",
                    if let Some(content) = content {
                        format!("#{system_id}:{tag_id}:{content}")
                    } else {
                        format!("#{system_id}:{tag_id}")
                    }
                )
            }
            (Self::UnsupportedTagAssignment { system_id, tag_id }, Language::English) => format!(
                "Tag \"#{system_id}:{tag_id}\" does not support being assigned to this kind of \
                 entity (user/group)."
            ),
            (Self::UnsupportedTagAssignment { system_id, tag_id }, Language::Swedish) => format!(
                "Taggen \"#{system_id}:{tag_id}\" stöder inte tilldelning till den här typen av \
                 entitet (användare/grupp)."
            ),
            (Self::MissingTagContent { system_id, tag_id }, Language::English) => {
                format!(
                    "Tag with key \"#{system_id}:{tag_id}\" requires a concrete content value to \
                     be specified on assignment."
                )
            }
            (Self::MissingTagContent { system_id, tag_id }, Language::Swedish) => {
                format!(
                    "Tagg med nyckel \"#{system_id}:{tag_id}\" kräver att en konkret \
                     innehållsvärde anges vid tilldelning."
                )
            }
            (Self::ExtraneousTagContent { system_id, tag_id }, Language::English) => {
                format!("Tag with key \"#{system_id}:{tag_id}\" does not support a content value.")
            }
            (Self::ExtraneousTagContent { system_id, tag_id }, Language::Swedish) => {
                format!("Tagg med nyckel \"#{system_id}:{tag_id}\" stöder inte en innehållsvärde.")
            }
            (
                Self::InvalidSubtag {
                    child_system_id,
                    child_tag_id,
                },
                Language::English,
            ) => {
                format!(
                    "The tag with key \"#{child_system_id}:{child_tag_id}\" cannot be added as a \
                     subtag to this tag because it would lead to an infinite assignment loop, \
                     since this tag is already a (potentially indirect) subtag of the specified \
                     \"#{child_system_id}:{child_tag_id}\" tag."
                )
            }
            (
                Self::InvalidSubtag {
                    child_system_id,
                    child_tag_id,
                },
                Language::Swedish,
            ) => {
                format!(
                    "Taggen med nyckeln \"#{child_system_id}:{child_tag_id}\" kan inte läggas \
                     till som en subtagg till den här taggen på grund av att den skulle leda till \
                     en oändlig tilldelningsloop, eftersom denna tagg redan är en (potentiellt \
                     indirekt) subtagg till den avgivna \"#{child_system_id}:{child_tag_id}\" \
                     taggen."
                )
            }
            (
                Self::DuplicateSubtag {
                    child_system_id,
                    child_tag_id,
                },
                Language::English,
            ) => {
                format!(
                    "The tag with key \"#{child_system_id}:{child_tag_id}\" is already a subtag \
                     of this tag."
                )
            }
            (
                Self::DuplicateSubtag {
                    child_system_id,
                    child_tag_id,
                },
                Language::Swedish,
            ) => {
                format!(
                    "Taggen med nyckeln \"#{child_system_id}:{child_tag_id}\" är redan en subtagg \
                     till denna tagg."
                )
            }
            (Self::NoSuchGroup { id, domain }, Language::English) => {
                format!("Could not find any group with key \"{id}@{domain}\".")
            }
            (Self::NoSuchGroup { id, domain }, Language::Swedish) => {
                format!("Kunde inte hitta någon grupp med nyckel \"{id}@{domain}\".")
            }
            (Self::DuplicateGroupId { id, domain }, Language::English) => {
                format!("ID \"{id}\" is already in use by another group in domain \"{domain}\".")
            }
            (Self::DuplicateGroupId { id, domain }, Language::Swedish) => {
                format!("ID \"{id}\" används redan av en annan grupp i domänen \"{domain}\".")
            }
            (
                Self::InvalidSubgroup {
                    child_id,
                    child_domain,
                },
                Language::English,
            ) => {
                format!(
                    "The group with key \"{child_id}@{child_domain}\" cannot be added as a \
                     subgroup to this group because it would lead to an infinite membership loop, \
                     since this group is already a (potentially indirect) subgroup of \
                     \"{child_id}@{child_domain}\"."
                )
            }
            (
                Self::InvalidSubgroup {
                    child_id,
                    child_domain,
                },
                Language::Swedish,
            ) => {
                format!(
                    "Gruppen med nyckel \"{child_id}@{child_domain}\" kan inte läggas till som en \
                     undergrupp till den här gruppen på grund av att den skulle leda till en \
                     oändlig medlemsloop, eftersom denna grupp redan är en (potentiellt indirekt) \
                     undergrupp av \"{child_id}@{child_domain}\"."
                )
            }
            (
                Self::DuplicateSubgroup {
                    child_id: id,
                    child_domain: domain,
                },
                Language::English,
            ) => {
                format!("The group with key \"{id}@{domain}\" is already a subgroup of this group.")
            }
            (
                Self::DuplicateSubgroup {
                    child_id: id,
                    child_domain: domain,
                },
                Language::Swedish,
            ) => {
                format!(
                    "Gruppen med nyckel \"{id}@{domain}\" är redan en undergrupp till denna grupp."
                )
            }
            (Self::RedundantMembership { username }, Language::English) => {
                format!(
                    "User \"{username}\" is already a member of this group under the specified \
                     period with equivalent access rights."
                )
            }
            (Self::RedundantMembership { username }, Language::Swedish) => {
                format!(
                    "Användaren \"{username}\" är redan medlem i denna grupp under den angivna \
                     perioden med motsvarande åtkomsträttigheter."
                )
            }
            (Self::MembershipRemovalConflict, Language::English) => {
                "The membership could not be removed. No changes were made.".to_owned()
            }
            (Self::MembershipRemovalConflict, Language::Swedish) => {
                "Medlemskapet kunde inte tas bort. Inga ändringar gjordes.".to_owned()
            }
            (Self::InvalidMembershipInput, Language::English) => {
                "The username or membership date range is invalid.".to_owned()
            }
            (Self::InvalidMembershipInput, Language::Swedish) => {
                "Användarnamnet eller medlemskapets datumintervall är ogiltigt.".to_owned()
            }
            (Self::NoSuchMembership { id }, Language::English) => {
                format!("Could not find any group membership with key \"{id}\".")
            }
            (Self::NoSuchMembership { id }, Language::Swedish) => {
                format!("Kunde inte hitta något gruppmedlemskap med nyckel \"{id}\".")
            }
        }
    }
}

#[derive(Serialize, Deserialize)]
pub struct AppErrorDto {
    error: bool,
    info: InnerAppErrorDto,
}

impl From<AppError> for AppErrorDto {
    fn from(err: AppError) -> Self {
        Self {
            error: true,
            info: err.into(),
        }
    }
}

impl AppErrorDto {
    pub fn title(&self, lang: &Language) -> &'static str {
        self.info.title(lang)
    }

    pub fn description(&self, lang: &Language) -> String {
        self.info.description(lang)
    }
}
