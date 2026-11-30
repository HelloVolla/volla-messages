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

fn live_role_grants() -> ExternResult<Vec<(ActionHash, RoleGrant)>> {
    Ok(live_anchored_entries(ROLES_ANCHOR, LinkTypes::AllRoleGrants)?
        .into_iter()
        .filter_map(|(hash, entry)| match entry {
            EntryTypes::RoleGrant(grant) => Some((hash, grant)),
            _ => None,
        })
        .collect())
}

fn role_grants_for(agent: &AgentPubKey) -> ExternResult<Vec<ActionHash>> {
    Ok(live_role_grants()?
        .into_iter()
        .filter(|(_, grant)| &grant.for_agent == agent)
        .map(|(hash, _)| hash)
        .collect())
}

pub fn find_role_grant(agent: &AgentPubKey) -> ExternResult<Option<ActionHash>> {
    Ok(role_grants_for(agent)?.into_iter().next())
}

#[hdk_extern]
pub fn get_moderators(_: ()) -> ExternResult<Vec<AgentPubKey>> {
    let mut moderators = Vec::new();
    for (_, grant) in live_role_grants()? {
        if !moderators.contains(&grant.for_agent) {
            moderators.push(grant.for_agent);
        }
    }
    Ok(moderators)
}

#[hdk_extern]
pub fn get_role(input: ZomeFnInput<AgentPubKey>) -> ExternResult<ConversationRole> {
    if progenitor()?.is_some_and(|owner| owner == input.input) {
        return Ok(ConversationRole::Owner);
    }
    Ok(if find_role_grant(&input.input)?.is_some() {
        ConversationRole::Moderator
    } else {
        ConversationRole::Member
    })
}

#[hdk_extern]
pub fn grant_moderator_role(agent: AgentPubKey) -> ExternResult<()> {
    if find_role_grant(&agent)?.is_some() {
        return Ok(());
    }
    let role_grant_hash = create_entry(&EntryTypes::RoleGrant(RoleGrant { for_agent: agent }))?;
    create_link(
        Path::from(ROLES_ANCHOR).path_entry_hash()?,
        role_grant_hash,
        LinkTypes::AllRoleGrants,
        (),
    )?;
    Ok(())
}

#[hdk_extern]
pub fn revoke_moderator_role(agent: AgentPubKey) -> ExternResult<()> {
    for role_grant_hash in role_grants_for(&agent)? {
        delete_entry(role_grant_hash)?;
    }
    Ok(())
}

pub fn delete_as_authority(target: ActionHash) -> ExternResult<ActionHash> {
    let me = agent_info()?.agent_initial_pubkey;
    if progenitor()?.is_some_and(|owner| owner != me) {
        if let Some(role_evidence) = find_role_grant(&me)? {
            create_entry(&EntryTypes::RoleEvidenceEntry(RoleEvidenceEntry {
                role_evidence,
                target: target.clone(),
            }))?;
        }
    }
    delete_entry(target)
}
