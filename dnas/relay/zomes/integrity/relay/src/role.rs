use hdi::prelude::*;

use crate::{conversation_properties, EntryTypes, UnitEntryTypes};

pub const ROLES_ANCHOR: &str = "roles";
pub const MEMBERS_ANCHOR: &str = "members";
pub const BANS_ANCHOR: &str = "bans";
pub const CLOSED_ANCHOR: &str = "closed";

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub enum ConversationRole {
    Owner,
    Moderator,
    Member,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub enum GrantedRole {
    Moderator,
    Writer,
}

#[derive(Clone, PartialEq)]
#[hdk_entry_helper]
pub struct RoleGrant {
    pub for_agent: AgentPubKey,
    pub role: GrantedRole,
    pub granter_evidence: Option<ActionHash>,
}

pub fn validate_create_role_grant(
    action: TypedAction<EntryCreationData>,
    role_grant: RoleGrant,
) -> ExternResult<ValidateCallbackResult> {
    match role_grant.role {
        GrantedRole::Moderator => require_owner(action.author()),
        GrantedRole::Writer => {
            require_owner_or_moderator(action.author(), role_grant.granter_evidence)
        }
    }
}

pub fn validate_update_role_grant(
    _action: TypedAction<UpdateData>,
    _role_grant: RoleGrant,
    _original_action: TypedAction<EntryCreationData>,
    _original_role_grant: RoleGrant,
) -> ExternResult<ValidateCallbackResult> {
    Ok(ValidateCallbackResult::Invalid(
        "RoleGrant entries cannot be updated".to_string(),
    ))
}

pub fn validate_delete_role_grant(
    action: TypedAction<DeleteData>,
    _original_action: TypedAction<EntryCreationData>,
    original_role_grant: RoleGrant,
) -> ExternResult<ValidateCallbackResult> {
    match original_role_grant.role {
        GrantedRole::Moderator => require_owner(action.author()),
        GrantedRole::Writer => require_owner_or_moderator_for_delete(&action),
    }
}

pub fn validate_create_link_all_role_grants(
    action: TypedAction<CreateLinkData>,
    base_address: AnyLinkableHash,
    target_address: AnyLinkableHash,
    _tag: LinkTag,
) -> ExternResult<ValidateCallbackResult> {
    validate_create_anchor_link(&action, ROLES_ANCHOR, base_address, target_address, |entry| {
        matches!(entry, EntryTypes::RoleGrant(_))
    })
}

pub fn validate_delete_link_all_role_grants(
    _action: TypedAction<DeleteLinkData>,
    _original_action: TypedAction<CreateLinkData>,
    _base: AnyLinkableHash,
    _target: AnyLinkableHash,
    _tag: LinkTag,
) -> ExternResult<ValidateCallbackResult> {
    Ok(ValidateCallbackResult::Invalid(
        "AllRoleGrants links cannot be deleted".to_string(),
    ))
}

#[derive(Clone, PartialEq)]
#[hdk_entry_helper]
pub struct Membership {
    pub for_agent: AgentPubKey,
    #[serde(default)]
    pub issuer_evidence: Option<ActionHash>,
}

pub fn validate_create_membership(
    action: TypedAction<EntryCreationData>,
    membership: Membership,
) -> ExternResult<ValidateCallbackResult> {
    if action.author() != &membership.for_agent {
        return require_owner_or_moderator(action.author(), membership.issuer_evidence);
    }
    let Some(prev_action) = action.prev_action() else {
        return Ok(ValidateCallbackResult::Invalid(
            "a Membership cannot be the first action of a chain".to_string(),
        ));
    };
    if has_admitted_self_before(action.author(), prev_action)? {
        return Ok(ValidateCallbackResult::Invalid(
            "an agent can admit themselves only once; after removal only the owner or a Moderator can add them back"
                .to_string(),
        ));
    }
    Ok(ValidateCallbackResult::Valid)
}

fn has_admitted_self_before(author: &AgentPubKey, chain_top: &ActionHash) -> ExternResult<bool> {
    let membership_type = ScopedEntryDefIndex::try_from(UnitEntryTypes::Membership)?;
    let activity = must_get_agent_activity(
        author.clone(),
        ChainFilter::new(chain_top.clone()).include_cached_entries(),
    )?;
    for item in activity {
        let action = item.action.hashed.content;
        let (Some(EntryType::App(def)), Some(entry_hash)) = (action.entry_type(), action.entry_hash()) else {
            continue;
        };
        if def.zome_index != membership_type.zome_index || def.entry_index != membership_type.zome_type {
            continue;
        }
        let entry = match item.cached_entry {
            Some(entry) => entry,
            None => must_get_entry(entry_hash.clone())?.content,
        };
        if Membership::try_from(entry).is_ok_and(|membership| &membership.for_agent == author) {
            return Ok(true);
        }
    }
    Ok(false)
}

pub fn validate_delete_membership(
    action: TypedAction<DeleteData>,
    _original_action: TypedAction<EntryCreationData>,
    original_membership: Membership,
) -> ExternResult<ValidateCallbackResult> {
    if action.author() == &original_membership.for_agent {
        return Ok(ValidateCallbackResult::Valid);
    }
    require_owner_or_moderator_for_delete(&action)
}

pub fn validate_create_link_all_memberships(
    action: TypedAction<CreateLinkData>,
    base_address: AnyLinkableHash,
    target_address: AnyLinkableHash,
    _tag: LinkTag,
) -> ExternResult<ValidateCallbackResult> {
    validate_create_anchor_link(&action, MEMBERS_ANCHOR, base_address, target_address, |entry| {
        matches!(entry, EntryTypes::Membership(_))
    })
}

pub fn validate_delete_link_all_memberships(
    _action: TypedAction<DeleteLinkData>,
    _original_action: TypedAction<CreateLinkData>,
    _base: AnyLinkableHash,
    _target: AnyLinkableHash,
    _tag: LinkTag,
) -> ExternResult<ValidateCallbackResult> {
    Ok(ValidateCallbackResult::Invalid(
        "AllMemberships links cannot be deleted".to_string(),
    ))
}

#[derive(Clone, PartialEq)]
#[hdk_entry_helper]
pub struct Ban {
    pub for_agent: AgentPubKey,
    pub role_evidence: Option<ActionHash>,
}

pub fn validate_create_ban(
    action: TypedAction<EntryCreationData>,
    ban: Ban,
) -> ExternResult<ValidateCallbackResult> {
    if action.author() == &ban.for_agent {
        return Ok(ValidateCallbackResult::Invalid(
            "Cannot ban yourself".to_string(),
        ));
    }
    if is_owner(&ban.for_agent)? {
        return Ok(ValidateCallbackResult::Invalid(
            "The conversation owner cannot be banned".to_string(),
        ));
    }
    require_owner_or_moderator(action.author(), ban.role_evidence)
}

pub fn validate_delete_ban(
    action: TypedAction<DeleteData>,
    _original_action: TypedAction<EntryCreationData>,
    _original_ban: Ban,
) -> ExternResult<ValidateCallbackResult> {
    require_owner(action.author())
}

pub fn validate_create_link_all_bans(
    action: TypedAction<CreateLinkData>,
    base_address: AnyLinkableHash,
    target_address: AnyLinkableHash,
    _tag: LinkTag,
) -> ExternResult<ValidateCallbackResult> {
    validate_create_anchor_link(&action, BANS_ANCHOR, base_address, target_address, |entry| {
        matches!(entry, EntryTypes::Ban(_))
    })
}

pub fn validate_delete_link_all_bans(
    _action: TypedAction<DeleteLinkData>,
    _original_action: TypedAction<CreateLinkData>,
    _base: AnyLinkableHash,
    _target: AnyLinkableHash,
    _tag: LinkTag,
) -> ExternResult<ValidateCallbackResult> {
    Ok(ValidateCallbackResult::Invalid(
        "AllBans links cannot be deleted".to_string(),
    ))
}

#[derive(Clone, PartialEq)]
#[hdk_entry_helper]
pub struct Closed {
    pub closed_by: AgentPubKey,
}

pub fn validate_create_closed(
    action: TypedAction<EntryCreationData>,
    _closed: Closed,
) -> ExternResult<ValidateCallbackResult> {
    require_owner(action.author())
}

pub fn validate_delete_closed(
    _action: TypedAction<DeleteData>,
    _original_action: TypedAction<EntryCreationData>,
    _original_closed: Closed,
) -> ExternResult<ValidateCallbackResult> {
    Ok(ValidateCallbackResult::Invalid(
        "Closed entries cannot be deleted".to_string(),
    ))
}

pub fn validate_create_link_all_closed(
    action: TypedAction<CreateLinkData>,
    base_address: AnyLinkableHash,
    target_address: AnyLinkableHash,
    _tag: LinkTag,
) -> ExternResult<ValidateCallbackResult> {
    validate_create_anchor_link(&action, CLOSED_ANCHOR, base_address, target_address, |entry| {
        matches!(entry, EntryTypes::Closed(_))
    })
}

pub fn validate_delete_link_all_closed(
    _action: TypedAction<DeleteLinkData>,
    _original_action: TypedAction<CreateLinkData>,
    _base: AnyLinkableHash,
    _target: AnyLinkableHash,
    _tag: LinkTag,
) -> ExternResult<ValidateCallbackResult> {
    Ok(ValidateCallbackResult::Invalid(
        "AllClosed links cannot be deleted".to_string(),
    ))
}

pub fn validate_create_anchor_link(
    action: &TypedAction<CreateLinkData>,
    anchor: &str,
    base_address: AnyLinkableHash,
    target_address: AnyLinkableHash,
    is_expected_entry: fn(&EntryTypes) -> bool,
) -> ExternResult<ValidateCallbackResult> {
    if base_address.into_entry_hash() != Some(Path::from(anchor).path_entry_hash()?) {
        return Ok(ValidateCallbackResult::Invalid(format!(
            "link must be based on the {anchor} anchor"
        )));
    }
    let Some(target_hash) = target_address.into_action_hash() else {
        return Ok(ValidateCallbackResult::Invalid(
            "link target must be an action hash".to_string(),
        ));
    };
    let target = must_get_valid_record(target_hash)?;
    if !typed_entry(&target)?.as_ref().is_some_and(is_expected_entry) {
        return Ok(ValidateCallbackResult::Invalid(format!(
            "link from the {anchor} anchor targets the wrong entry type"
        )));
    }
    if target.action().author() != action.author() {
        return Ok(ValidateCallbackResult::Invalid(format!(
            "only the author of an entry may link it from the {anchor} anchor"
        )));
    }
    Ok(ValidateCallbackResult::Valid)
}

pub fn typed_entry(record: &Record) -> ExternResult<Option<EntryTypes>> {
    let Some(EntryType::App(app_entry_type)) = record.action().entry_type() else {
        return Ok(None);
    };
    let Some(entry) = record.entry().as_option() else {
        return Ok(None);
    };
    EntryTypes::deserialize_from_type(app_entry_type.zome_index, app_entry_type.entry_index, entry)
}

fn is_owner(agent: &AgentPubKey) -> ExternResult<bool> {
    Ok(conversation_properties()?.is_none_or(|props| &props.progenitor == agent))
}

fn require_owner(agent: &AgentPubKey) -> ExternResult<ValidateCallbackResult> {
    if is_owner(agent)? {
        Ok(ValidateCallbackResult::Valid)
    } else {
        Ok(ValidateCallbackResult::Invalid(
            "Only the conversation owner may perform this action".to_string(),
        ))
    }
}

fn cited_role(
    author: &AgentPubKey,
    evidence: Option<ActionHash>,
) -> ExternResult<Result<GrantedRole, String>> {
    let Some(evidence_hash) = evidence else {
        return Ok(Err(
            "author is not the conversation owner and provided no role evidence".to_string(),
        ));
    };
    Ok(match typed_entry(&must_get_valid_record(evidence_hash)?)? {
        Some(EntryTypes::RoleGrant(grant)) if &grant.for_agent == author => Ok(grant.role),
        Some(EntryTypes::RoleGrant(_)) => Err("role evidence is for a different agent".to_string()),
        _ => Err("role evidence must reference a RoleGrant entry".to_string()),
    })
}

pub fn require_owner_or_moderator(
    author: &AgentPubKey,
    evidence: Option<ActionHash>,
) -> ExternResult<ValidateCallbackResult> {
    if is_owner(author)? {
        return Ok(ValidateCallbackResult::Valid);
    }
    Ok(match cited_role(author, evidence)? {
        Ok(GrantedRole::Moderator) => ValidateCallbackResult::Valid,
        Ok(GrantedRole::Writer) => ValidateCallbackResult::Invalid(
            "role evidence is for Writer, not Moderator".to_string(),
        ),
        Err(reason) => ValidateCallbackResult::Invalid(reason),
    })
}

pub fn require_owner_moderator_or_writer(
    author: &AgentPubKey,
    evidence: Option<ActionHash>,
) -> ExternResult<ValidateCallbackResult> {
    if is_owner(author)? {
        return Ok(ValidateCallbackResult::Valid);
    }
    Ok(match cited_role(author, evidence)? {
        Ok(_) => ValidateCallbackResult::Valid,
        Err(reason) => ValidateCallbackResult::Invalid(reason),
    })
}

pub fn require_membership(
    author: &AgentPubKey,
    evidence: Option<ActionHash>,
    read_only: bool,
) -> ExternResult<ValidateCallbackResult> {
    if read_only {
        return require_owner_moderator_or_writer(author, evidence);
    }
    if is_owner(author)? {
        return Ok(ValidateCallbackResult::Valid);
    }
    let Some(evidence_hash) = evidence else {
        return Ok(ValidateCallbackResult::Invalid(
            "author is not a member of this conversation".to_string(),
        ));
    };
    let member = match typed_entry(&must_get_valid_record(evidence_hash)?)? {
        Some(EntryTypes::Membership(membership)) => membership.for_agent,
        Some(EntryTypes::RoleGrant(grant)) => grant.for_agent,
        _ => {
            return Ok(ValidateCallbackResult::Invalid(
                "membership evidence must reference a Membership or RoleGrant entry".to_string(),
            ));
        }
    };
    if &member != author {
        return Ok(ValidateCallbackResult::Invalid(
            "membership evidence is for a different agent".to_string(),
        ));
    }
    Ok(ValidateCallbackResult::Valid)
}

#[derive(Clone, PartialEq)]
#[hdk_entry_helper]
pub struct RoleEvidenceEntry {
    pub role_evidence: ActionHash,
    pub target: ActionHash,
}

pub fn validate_create_role_evidence_entry(
    action: TypedAction<EntryCreationData>,
    role_evidence_entry: RoleEvidenceEntry,
) -> ExternResult<ValidateCallbackResult> {
    require_owner_or_moderator(action.author(), Some(role_evidence_entry.role_evidence))
}

pub fn validate_update_role_evidence_entry(
    _action: TypedAction<UpdateData>,
    _role_evidence_entry: RoleEvidenceEntry,
    _original_action: TypedAction<EntryCreationData>,
    _original_role_evidence_entry: RoleEvidenceEntry,
) -> ExternResult<ValidateCallbackResult> {
    Ok(ValidateCallbackResult::Invalid(
        "RoleEvidenceEntry entries cannot be updated".to_string(),
    ))
}

pub fn validate_delete_role_evidence_entry(
    _action: TypedAction<DeleteData>,
    _original_action: TypedAction<EntryCreationData>,
    _original_role_evidence_entry: RoleEvidenceEntry,
) -> ExternResult<ValidateCallbackResult> {
    Ok(ValidateCallbackResult::Invalid(
        "RoleEvidenceEntry entries cannot be deleted".to_string(),
    ))
}

pub fn require_owner_or_moderator_for_delete(
    action: &TypedAction<DeleteData>,
) -> ExternResult<ValidateCallbackResult> {
    if is_owner(action.author())? {
        return Ok(ValidateCallbackResult::Valid);
    }
    let Some(prev_action) = action.prev_action().cloned() else {
        return Ok(ValidateCallbackResult::Invalid(
            "Delete action has no previous action".to_string(),
        ));
    };
    match typed_entry(&must_get_valid_record(prev_action)?)? {
        Some(EntryTypes::RoleEvidenceEntry(evidence)) if evidence.target == action.data.deletes_address => {
            Ok(ValidateCallbackResult::Valid)
        }
        _ => Ok(ValidateCallbackResult::Invalid(
            "a non-owner delete must directly follow a RoleEvidenceEntry for the deleted action"
                .to_string(),
        )),
    }
}
