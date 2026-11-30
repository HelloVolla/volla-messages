use hdk::prelude::*;
use relay_integrity::*;

use crate::helper::ZomeFnInput;

pub fn progenitor() -> ExternResult<Option<AgentPubKey>> {
    Ok(conversation_properties()?.map(|props| props.progenitor))
}

pub fn live_anchored_entries(
    anchor: &str,
    link_type: LinkTypes,
) -> ExternResult<Vec<(ActionHash, EntryTypes)>> {
    let links = get_links(
        LinkQuery {
            base: Path::from(anchor).path_entry_hash()?.into(),
            link_type: link_type.try_into_filter()?,
            tag_prefix: None,
            after: None,
            before: None,
            author: None,
        },
        GetStrategy::Local,
    )?;
    let mut entries = Vec::new();
    for link in links {
        let Some(action_hash) = link.target.into_action_hash() else {
            continue;
        };
        let Some(Details::Record(details)) = get_details(action_hash.clone(), GetOptions::local())?
        else {
            continue;
        };
        if !details.deletes.is_empty() {
            continue;
        }
        if let Some(entry) = typed_entry(&details.record)? {
            entries.push((action_hash, entry));
        }
    }
    Ok(entries)
}

fn live_role_grants(role: GrantedRole) -> ExternResult<Vec<(ActionHash, RoleGrant)>> {
    Ok(live_anchored_entries(ROLES_ANCHOR, LinkTypes::AllRoleGrants)?
        .into_iter()
        .filter_map(|(hash, entry)| match entry {
            EntryTypes::RoleGrant(grant) if grant.role == role => Some((hash, grant)),
            _ => None,
        })
        .collect())
}

fn role_grants_for(agent: &AgentPubKey, role: GrantedRole) -> ExternResult<Vec<ActionHash>> {
    Ok(live_role_grants(role)?
        .into_iter()
        .filter(|(_, grant)| &grant.for_agent == agent)
        .map(|(hash, _)| hash)
        .collect())
}

pub fn find_role_grant(agent: &AgentPubKey, role: GrantedRole) -> ExternResult<Option<ActionHash>> {
    Ok(role_grants_for(agent, role)?.into_iter().next())
}

fn agents_with_role(role: GrantedRole) -> ExternResult<Vec<AgentPubKey>> {
    let mut agents = Vec::new();
    for (_, grant) in live_role_grants(role)? {
        if !agents.contains(&grant.for_agent) {
            agents.push(grant.for_agent);
        }
    }
    Ok(agents)
}

#[hdk_extern]
pub fn get_moderators(_: ()) -> ExternResult<Vec<AgentPubKey>> {
    agents_with_role(GrantedRole::Moderator)
}

#[hdk_extern]
pub fn get_writers(_: ()) -> ExternResult<Vec<AgentPubKey>> {
    agents_with_role(GrantedRole::Writer)
}

pub fn find_message_role_evidence() -> ExternResult<Option<ActionHash>> {
    let Some(props) = conversation_properties()? else {
        return Ok(None);
    };
    let me = agent_info()?.agent_initial_pubkey;
    if props.progenitor == me {
        return Ok(None);
    }
    if props.mode != ConversationMode::ModeratedReadOnly {
        return join_as_member().map(Some);
    }
    match find_role_grant(&me, GrantedRole::Moderator)? {
        Some(hash) => Ok(Some(hash)),
        None => find_role_grant(&me, GrantedRole::Writer),
    }
}

#[hdk_extern]
pub fn get_role(input: ZomeFnInput<AgentPubKey>) -> ExternResult<ConversationRole> {
    if progenitor()?.is_some_and(|owner| owner == input.input) {
        return Ok(ConversationRole::Owner);
    }
    Ok(if find_role_grant(&input.input, GrantedRole::Moderator)?.is_some() {
        ConversationRole::Moderator
    } else {
        ConversationRole::Member
    })
}

#[hdk_extern]
pub fn grant_moderator_role(agent: AgentPubKey) -> ExternResult<()> {
    create_role_grant(agent, GrantedRole::Moderator, None)
}

#[hdk_extern]
pub fn revoke_moderator_role(agent: AgentPubKey) -> ExternResult<()> {
    for role_grant_hash in role_grants_for(&agent, GrantedRole::Moderator)? {
        delete_entry(role_grant_hash)?;
    }
    Ok(())
}

#[hdk_extern]
pub fn grant_writer_role(agent: AgentPubKey) -> ExternResult<()> {
    let me = agent_info()?.agent_initial_pubkey;
    let granter_evidence = find_role_grant(&me, GrantedRole::Moderator)?;
    create_role_grant(agent, GrantedRole::Writer, granter_evidence)
}

#[hdk_extern]
pub fn revoke_writer_role(agent: AgentPubKey) -> ExternResult<()> {
    for role_grant_hash in role_grants_for(&agent, GrantedRole::Writer)? {
        delete_as_authority(role_grant_hash)?;
    }
    Ok(())
}

fn create_role_grant(
    agent: AgentPubKey,
    role: GrantedRole,
    granter_evidence: Option<ActionHash>,
) -> ExternResult<()> {
    if find_role_grant(&agent, role.clone())?.is_some() {
        return Ok(());
    }
    let role_grant_hash = create_entry(&EntryTypes::RoleGrant(RoleGrant {
        for_agent: agent,
        role,
        granter_evidence,
    }))?;
    create_link(
        Path::from(ROLES_ANCHOR).path_entry_hash()?,
        role_grant_hash,
        LinkTypes::AllRoleGrants,
        (),
    )?;
    Ok(())
}

fn live_memberships() -> ExternResult<Vec<(ActionHash, Membership)>> {
    Ok(live_anchored_entries(MEMBERS_ANCHOR, LinkTypes::AllMemberships)?
        .into_iter()
        .filter_map(|(hash, entry)| match entry {
            EntryTypes::Membership(membership) => Some((hash, membership)),
            _ => None,
        })
        .collect())
}

fn memberships_for(agent: &AgentPubKey) -> ExternResult<Vec<ActionHash>> {
    Ok(live_memberships()?
        .into_iter()
        .filter(|(_, membership)| &membership.for_agent == agent)
        .map(|(hash, _)| hash)
        .collect())
}

fn find_membership(agent: &AgentPubKey) -> ExternResult<Option<ActionHash>> {
    Ok(memberships_for(agent)?.into_iter().next())
}

#[hdk_extern]
pub fn get_members(_: ()) -> ExternResult<Vec<AgentPubKey>> {
    let mut members = Vec::new();
    for (_, membership) in live_memberships()? {
        if !members.contains(&membership.for_agent) {
            members.push(membership.for_agent);
        }
    }
    Ok(members)
}

#[hdk_extern]
pub fn create_membership(_: ()) -> ExternResult<()> {
    join_as_member()?;
    Ok(())
}

fn join_as_member() -> ExternResult<ActionHash> {
    let me = agent_info()?.agent_initial_pubkey;
    if let Some(membership_hash) = find_membership(&me)? {
        return Ok(membership_hash);
    }
    if is_closed(())? {
        return Err(wasm_error!(WasmErrorInner::Guest(
            "This conversation is closed".to_string()
        )));
    }
    if find_ban(&me)?.is_some() {
        return Err(wasm_error!(WasmErrorInner::Guest(
            "You have been banned from this conversation".to_string()
        )));
    }
    if has_admitted_self_before(&me)? {
        return Err(wasm_error!(WasmErrorInner::Guest(
            "You were removed from this conversation".to_string()
        )));
    }
    create_membership_for(me, None)
}

fn has_admitted_self_before(me: &AgentPubKey) -> ExternResult<bool> {
    let own_memberships = query(
        ChainQueryFilter::new()
            .entry_type(UnitEntryTypes::Membership.try_into()?)
            .include_entries(true),
    )?;
    for record in own_memberships {
        if let Some(EntryTypes::Membership(membership)) = typed_entry(&record)? {
            if &membership.for_agent == me {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

#[hdk_extern]
pub fn add_member(agent: AgentPubKey) -> ExternResult<()> {
    if find_membership(&agent)?.is_some() {
        return Ok(());
    }
    if is_closed(())? {
        return Err(wasm_error!(WasmErrorInner::Guest(
            "This conversation is closed".to_string()
        )));
    }
    if find_ban(&agent)?.is_some() {
        return Err(wasm_error!(WasmErrorInner::Guest(
            "This agent is banned from the conversation".to_string()
        )));
    }
    let me = agent_info()?.agent_initial_pubkey;
    create_membership_for(agent, find_role_grant(&me, GrantedRole::Moderator)?)?;
    Ok(())
}

fn create_membership_for(
    agent: AgentPubKey,
    issuer_evidence: Option<ActionHash>,
) -> ExternResult<ActionHash> {
    let membership_hash = create_entry(&EntryTypes::Membership(Membership {
        for_agent: agent,
        issuer_evidence,
    }))?;
    create_link(
        Path::from(MEMBERS_ANCHOR).path_entry_hash()?,
        membership_hash.clone(),
        LinkTypes::AllMemberships,
        (),
    )?;
    Ok(membership_hash)
}

#[derive(Serialize, Deserialize, Debug)]
pub struct RemovedMember {
    pub agent: AgentPubKey,
    pub removed_at: Timestamp,
}

#[hdk_extern]
pub fn get_removed_members(_: ()) -> ExternResult<Vec<RemovedMember>> {
    let links = get_links(
        LinkQuery {
            base: Path::from(MEMBERS_ANCHOR).path_entry_hash()?.into(),
            link_type: LinkTypes::AllMemberships.try_into_filter()?,
            tag_prefix: None,
            after: None,
            before: None,
            author: None,
        },
        GetStrategy::Local,
    )?;
    let mut live: Vec<AgentPubKey> = Vec::new();
    let mut removed: Vec<RemovedMember> = Vec::new();
    for link in links {
        let Some(action_hash) = link.target.into_action_hash() else {
            continue;
        };
        let Some(Details::Record(details)) = get_details(action_hash, GetOptions::local())? else {
            continue;
        };
        let Some(EntryTypes::Membership(membership)) = typed_entry(&details.record)? else {
            continue;
        };
        let Some(removed_at) = details.deletes.iter().map(|delete| delete.action().timestamp()).max() else {
            live.push(membership.for_agent);
            continue;
        };
        match removed.iter_mut().find(|r| r.agent == membership.for_agent) {
            Some(existing) if existing.removed_at < removed_at => existing.removed_at = removed_at,
            Some(_) => {}
            None => removed.push(RemovedMember {
                agent: membership.for_agent,
                removed_at,
            }),
        }
    }
    removed.retain(|r| !live.contains(&r.agent));
    Ok(removed)
}

#[hdk_extern]
pub fn remove_member(agent: AgentPubKey) -> ExternResult<()> {
    for role in [GrantedRole::Writer, GrantedRole::Moderator] {
        for role_grant_hash in role_grants_for(&agent, role)? {
            delete_as_authority(role_grant_hash)?;
        }
    }
    for membership_hash in memberships_for(&agent)? {
        delete_as_authority(membership_hash)?;
    }
    Ok(())
}

fn live_bans() -> ExternResult<Vec<(ActionHash, Ban)>> {
    Ok(live_anchored_entries(BANS_ANCHOR, LinkTypes::AllBans)?
        .into_iter()
        .filter_map(|(hash, entry)| match entry {
            EntryTypes::Ban(ban) => Some((hash, ban)),
            _ => None,
        })
        .collect())
}

fn bans_for(agent: &AgentPubKey) -> ExternResult<Vec<ActionHash>> {
    Ok(live_bans()?
        .into_iter()
        .filter(|(_, ban)| &ban.for_agent == agent)
        .map(|(hash, _)| hash)
        .collect())
}

pub fn find_ban(agent: &AgentPubKey) -> ExternResult<Option<ActionHash>> {
    Ok(bans_for(agent)?.into_iter().next())
}

#[hdk_extern]
pub fn ban_member(agent: AgentPubKey) -> ExternResult<()> {
    remove_member(agent.clone())?;
    if find_ban(&agent)?.is_some() {
        return Ok(());
    }
    let me = agent_info()?.agent_initial_pubkey;
    let ban_hash = create_entry(&EntryTypes::Ban(Ban {
        for_agent: agent,
        role_evidence: find_role_grant(&me, GrantedRole::Moderator)?,
    }))?;
    create_link(
        Path::from(BANS_ANCHOR).path_entry_hash()?,
        ban_hash,
        LinkTypes::AllBans,
        (),
    )?;
    Ok(())
}

#[hdk_extern]
pub fn unban_member(agent: AgentPubKey) -> ExternResult<()> {
    let me = agent_info()?.agent_initial_pubkey;
    if progenitor()?.is_some_and(|owner| owner != me) {
        return Err(wasm_error!(WasmErrorInner::Guest(
            "Only the conversation owner can lift a ban".to_string()
        )));
    }
    for ban_hash in bans_for(&agent)? {
        delete_entry(ban_hash)?;
    }
    add_member(agent)
}

#[hdk_extern]
pub fn get_banned(_: ()) -> ExternResult<Vec<AgentPubKey>> {
    let mut banned = Vec::new();
    for (_, ban) in live_bans()? {
        if !banned.contains(&ban.for_agent) {
            banned.push(ban.for_agent);
        }
    }
    Ok(banned)
}

#[hdk_extern]
pub fn is_closed(_: ()) -> ExternResult<bool> {
    Ok(get_closed_at(())?.is_some())
}

#[hdk_extern]
pub fn get_closed_at(_: ()) -> ExternResult<Option<Timestamp>> {
    let mut closed_at: Option<Timestamp> = None;
    for (hash, _) in live_anchored_entries(CLOSED_ANCHOR, LinkTypes::AllClosed)? {
        if let Some(record) = get(hash, GetOptions::local())? {
            let timestamp = record.action().timestamp();
            closed_at = Some(closed_at.map_or(timestamp, |earliest| earliest.min(timestamp)));
        }
    }
    Ok(closed_at)
}

#[hdk_extern]
pub fn close_conversation(_: ()) -> ExternResult<()> {
    let me = agent_info()?.agent_initial_pubkey;
    let closed_hash = create_entry(&EntryTypes::Closed(Closed { closed_by: me }))?;
    create_link(
        Path::from(CLOSED_ANCHOR).path_entry_hash()?,
        closed_hash,
        LinkTypes::AllClosed,
        (),
    )?;
    Ok(())
}

pub fn delete_as_authority(target: ActionHash) -> ExternResult<ActionHash> {
    let me = agent_info()?.agent_initial_pubkey;
    if progenitor()?.is_some_and(|owner| owner != me) {
        if let Some(role_evidence) = find_role_grant(&me, GrantedRole::Moderator)? {
            create_entry(&EntryTypes::RoleEvidenceEntry(RoleEvidenceEntry {
                role_evidence,
                target: target.clone(),
            }))?;
        }
    }
    delete_entry(target)
}
