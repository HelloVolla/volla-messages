pub mod contact;
pub use contact::*;
pub mod message;
pub use message::*;
pub mod config;
pub use config::*;
pub mod migration_info;
pub use migration_info::*;
pub mod role;
pub use role::*;
use hdi::prelude::*;

pub const MESSAGES_PATH_PREFIX: &str = "msg";

pub fn messages_path(bucket: u32) -> Path {
    Path::from(format!("{}.{}", MESSAGES_PATH_PREFIX, bucket))
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "type")]
#[hdk_entry_types]
#[unit_enum(UnitEntryTypes)]
pub enum EntryTypes {
    Config(Config),
    Message(Message),
    Contact(Contact),
    #[entry_type(visibility = "private")]
    MigrationInfoPrivate(MigrationInfo),
    MigrationInfoPublic(MigrationInfo),
    RoleGrant(RoleGrant),
    Membership(Membership),
    Closed(Closed),
    Ban(Ban),
    RoleEvidenceEntry(RoleEvidenceEntry),
}

#[derive(Serialize, Deserialize)]
#[hdk_link_types]
pub enum LinkTypes {
    ConfigUpdates,
    MessageUpdates,
    AllMessages,
    ContactToContacts,
    ContactUpdates,
    AllContacts,
    AgentToMigrationInfo,
    AllRoleGrants,
    AllMemberships,
    AllClosed,
    AllBans,
}

#[derive(Serialize, Deserialize, Debug, SerializedBytes, Clone)]
pub struct MembraneProofData {
    pub conversation_id: String,
    pub for_agent: AgentPubKey,
    pub as_role: u32,
}

#[derive(Serialize, Deserialize, Debug, SerializedBytes)]
pub struct MembraneProofEnvelope {
    pub signature: Signature,
    pub data: MembraneProofData,
}

#[derive(Serialize, Deserialize, Debug, Clone, SerializedBytes, PartialEq)]
pub enum Privacy {
    Private,
    Public,
}

#[derive(Serialize, Deserialize, Debug, Clone, SerializedBytes, PartialEq, Default)]
pub enum ConversationMode {
    #[default]
    Unmoderated,
    Moderated,
    ModeratedReadOnly,
}

#[derive(Serialize, Deserialize, Debug, SerializedBytes, Clone)]
pub struct Properties {
    pub created: Timestamp,
    pub privacy: Privacy,
    pub progenitor: AgentPubKey,
    #[serde(default)]
    pub mode: ConversationMode,
}

pub fn conversation_properties() -> ExternResult<Option<Properties>> {
    let properties = dna_info()?.modifiers.properties;
    if properties.bytes().len() == 1 {
        return Ok(None);
    }
    Properties::try_from(properties)
        .map(Some)
        .map_err(|e| wasm_error!(e))
}

pub fn check_agent(
    agent_pub_key: AgentPubKey,
    membrane_proof: Option<MembraneProof>,
) -> ExternResult<ValidateCallbackResult> {
    let Some(props) = conversation_properties()? else {
        return Ok(ValidateCallbackResult::Valid);
    };
    if props.privacy == Privacy::Public {
        return Ok(ValidateCallbackResult::Valid);
    }
    if agent_pub_key == props.progenitor {
        return Ok(ValidateCallbackResult::Valid);
    }
    match membrane_proof {
        None => {
            Ok(
                ValidateCallbackResult::Invalid(
                    "membrane proof must be provided".to_string(),
                ),
            )
        }
        Some(serialized_proof) => {
            let envelope = MembraneProofEnvelope::try_from((*serialized_proof).clone())
                .map_err(|e| wasm_error!(e))?;
            if envelope.data.conversation_id != dna_info()?.modifiers.network_seed {
                return Ok(
                    ValidateCallbackResult::Invalid(
                        "membrane proof is not for this conversation".to_string(),
                    ),
                );
            }
            if envelope.data.for_agent != agent_pub_key {
                return Ok(
                    ValidateCallbackResult::Invalid(
                        "membrane proof is not for this agent".to_string(),
                    ),
                );
            }
            if verify_signature(props.progenitor, envelope.signature, envelope.data)? {
                return Ok(ValidateCallbackResult::Valid);
            }
            Ok(
                ValidateCallbackResult::Invalid(
                    "membrane proof signature invalid".to_string(),
                ),
            )
        }
    }
}

#[hdk_extern]
pub fn genesis_self_check(
    data: GenesisSelfCheckData,
) -> ExternResult<ValidateCallbackResult> {
    check_agent(data.agent_key, data.membrane_proof)
}

pub fn validate_agent_joining(
    agent_pub_key: AgentPubKey,
    membrane_proof: &Option<MembraneProof>,
) -> ExternResult<ValidateCallbackResult> {
    check_agent(agent_pub_key, (*membrane_proof).clone())
}

#[hdk_extern]
pub fn validate(op: Op) -> ExternResult<ValidateCallbackResult> {
    match op.flattened::<EntryTypes, LinkTypes>()? {
        FlatOp::CreateEntry(op_entry) => match op_entry {
            OpEntry::CreateEntry { app_entry, action } => {
                let action = TypedAction {
                    header: action.header,
                    data: EntryCreationData::Create(action.data),
                };
                match app_entry {
                    EntryTypes::Config(config) => validate_create_config(action, config),
                    EntryTypes::Message(message) => validate_create_message(action, message),
                    EntryTypes::Contact(contact) => validate_create_contact(action, contact),
                    EntryTypes::MigrationInfoPrivate(info) | EntryTypes::MigrationInfoPublic(info) => {
                        validate_create_migration_info(action, info)
                    }
                    EntryTypes::RoleGrant(role_grant) => validate_create_role_grant(action, role_grant),
                    EntryTypes::Closed(closed) => validate_create_closed(action, closed),
                    EntryTypes::Ban(ban) => validate_create_ban(action, ban),
                    EntryTypes::Membership(membership) => validate_create_membership(action, membership),
                    EntryTypes::RoleEvidenceEntry(role_evidence_entry) => validate_create_role_evidence_entry(action, role_evidence_entry),
                }
            }
            OpEntry::UpdateEntry { app_entry, action } => {
                let action = TypedAction {
                    header: action.header,
                    data: EntryCreationData::Update(action.data),
                };
                match app_entry {
                    EntryTypes::Config(config) => validate_create_config(action, config),
                    EntryTypes::Message(message) => validate_create_message(action, message),
                    EntryTypes::Contact(contact) => validate_create_contact(action, contact),
                    EntryTypes::MigrationInfoPrivate(_) | EntryTypes::MigrationInfoPublic(_) => {
                        validate_update_migration_info()
                    }
                    EntryTypes::RoleGrant(role_grant) => validate_create_role_grant(action, role_grant),
                    EntryTypes::Closed(_) => Ok(ValidateCallbackResult::Invalid(
                        "Closed entries cannot be updated".to_string(),
                    )),
                    EntryTypes::Ban(_) => Ok(ValidateCallbackResult::Invalid(
                        "Ban entries cannot be updated".to_string(),
                    )),
                    EntryTypes::Membership(_) => Ok(ValidateCallbackResult::Invalid(
                        "Membership entries cannot be updated".to_string(),
                    )),
                    EntryTypes::RoleEvidenceEntry(role_evidence_entry) => validate_create_role_evidence_entry(action, role_evidence_entry),
                }
            }
            _ => Ok(ValidateCallbackResult::Valid),
        },
        FlatOp::Update(update_entry) => match update_entry {
            OpUpdate::Entry { app_entry, action } => {
                let original_action_hash = action.original_action_address.clone();
                let original_action = must_get_action(original_action_hash.clone())?
                    .action()
                    .to_owned();
                let original_create_action =
                    match TypedAction::<EntryCreationData>::try_from(original_action) {
                        Ok(action) => action,
                        Err(e) => {
                            return Ok(ValidateCallbackResult::Invalid(format!(
                                "Expected original action to create an entry: {e:?}"
                            )));
                        }
                    };
                match app_entry {
                    EntryTypes::Contact(contact) => {
                        let original_app_entry = must_get_valid_record(original_action_hash)?;
                        let original_contact = match Contact::try_from(original_app_entry) {
                            Ok(entry) => entry,
                            Err(e) => {
                                return Ok(ValidateCallbackResult::Invalid(format!(
                                    "Expected to get Contact from Record: {e:?}"
                                )));
                            }
                        };
                        validate_update_contact(
                            action,
                            contact,
                            original_create_action,
                            original_contact,
                        )
                    }
                    EntryTypes::Message(message) => {
                        validate_update_message(action, original_create_action, message)
                    }
                    EntryTypes::Config(config) => validate_update_config(action, config),
                    EntryTypes::MigrationInfoPrivate(_) | EntryTypes::MigrationInfoPublic(_) => {
                        validate_update_migration_info()
                    }
                    EntryTypes::RoleGrant(role_grant) => {
                        let original_app_entry = must_get_valid_record(original_action_hash)?;
                        let original_role_grant = match RoleGrant::try_from(original_app_entry) {
                            Ok(entry) => entry,
                            Err(e) => {
                                return Ok(ValidateCallbackResult::Invalid(format!(
                                    "Expected to get RoleGrant from Record: {e:?}"
                                )));
                            }
                        };
                        validate_update_role_grant(
                            action,
                            role_grant,
                            original_create_action,
                            original_role_grant,
                        )
                    }
                    EntryTypes::Closed(_) => Ok(ValidateCallbackResult::Invalid(
                        "Closed entries cannot be updated".to_string(),
                    )),
                    EntryTypes::Ban(_) => Ok(ValidateCallbackResult::Invalid(
                        "Ban entries cannot be updated".to_string(),
                    )),
                    EntryTypes::Membership(_) => Ok(ValidateCallbackResult::Invalid(
                        "Membership entries cannot be updated".to_string(),
                    )),
                    EntryTypes::RoleEvidenceEntry(role_evidence_entry) => {
                        let original_app_entry = must_get_valid_record(original_action_hash)?;
                        let original_role_evidence_entry = match RoleEvidenceEntry::try_from(original_app_entry) {
                            Ok(entry) => entry,
                            Err(e) => {
                                return Ok(ValidateCallbackResult::Invalid(format!(
                                    "Expected to get RoleEvidenceEntry from Record: {e:?}"
                                )));
                            }
                        };
                        validate_update_role_evidence_entry(
                            action,
                            role_evidence_entry,
                            original_create_action,
                            original_role_evidence_entry,
                        )
                    }
                }
            }
            _ => Ok(ValidateCallbackResult::Valid),
        },
        FlatOp::Delete(OpDelete { action }) => {
            let original_action_hash = action.deletes_address.clone();
            let original_record = must_get_valid_record(original_action_hash)?;
            let original_record_action = original_record.action().clone();
            let original_action =
                match TypedAction::<EntryCreationData>::try_from(original_record_action) {
                    Ok(action) => action,
                    Err(e) => {
                        return Ok(ValidateCallbackResult::Invalid(format!(
                            "Expected original action to create an entry: {e:?}"
                        )));
                    }
                };
            let app_entry_type = match original_action.entry_type() {
                EntryType::App(app_entry_type) => app_entry_type.clone(),
                _ => {
                    return Ok(ValidateCallbackResult::Valid);
                }
            };
            let entry = match original_record.entry().as_option() {
                Some(entry) => entry,
                // Validators cannot see a private entry's content; only who
                // wrote it. Today the only private type is migration info.
                None if !original_action.entry_type().visibility().is_public() => {
                    return validate_delete_migration_info(action, original_action);
                }
                None => {
                    return Ok(ValidateCallbackResult::Invalid(
                        "Original record for a delete must contain an entry".to_string(),
                    ));
                }
            };
            let original_app_entry = match EntryTypes::deserialize_from_type(
                app_entry_type.zome_index,
                app_entry_type.entry_index,
                entry,
            )? {
                Some(app_entry) => app_entry,
                None => {
                    return Ok(ValidateCallbackResult::Invalid(
                        "Original app entry must be one of the defined entry types for this zome"
                            .to_string(),
                    ));
                }
            };
            match original_app_entry {
                EntryTypes::Contact(original_contact) => {
                    validate_delete_contact(action, original_action, original_contact)
                }
                EntryTypes::Message(original_message) => {
                    validate_delete_message(action, original_action, original_message)
                }
                EntryTypes::Config(_original_config) => Ok(ValidateCallbackResult::Invalid(
                    "Cannot delete Config Entry".to_string(),
                )),
                EntryTypes::MigrationInfoPrivate(_) | EntryTypes::MigrationInfoPublic(_) => {
                    validate_delete_migration_info(action, original_action)
                }
                EntryTypes::RoleGrant(original_role_grant) => {
                    validate_delete_role_grant(action, original_action, original_role_grant)
                }
                EntryTypes::Closed(original_closed) => {
                    validate_delete_closed(action, original_action, original_closed)
                }
                EntryTypes::Ban(original_ban) => {
                    validate_delete_ban(action, original_action, original_ban)
                }
                EntryTypes::Membership(original_membership) => {
                    validate_delete_membership(action, original_action, original_membership)
                }
                EntryTypes::RoleEvidenceEntry(original_role_evidence_entry) => {
                    validate_delete_role_evidence_entry(action, original_action, original_role_evidence_entry)
                }
            }
        }
        FlatOp::Link(OpLink::CreateLink { link_type, action }) => {
            let base_address = action.base_address.clone();
            let target_address = action.target_address.clone();
            let tag = action.tag.clone();
            match link_type {
                LinkTypes::ConfigUpdates => {
                    validate_create_link_config_updates(action, base_address, target_address, tag)
                }
                LinkTypes::MessageUpdates => {
                    validate_create_link_message_updates(action, base_address, target_address, tag)
                }
                LinkTypes::AllMessages => {
                    validate_create_link_all_messages(action, base_address, target_address, tag)
                }
                LinkTypes::ContactToContacts => validate_create_link_contact_to_contacts(
                    action,
                    base_address,
                    target_address,
                    tag,
                ),
                LinkTypes::ContactUpdates => {
                    validate_create_link_contact_updates(action, base_address, target_address, tag)
                }
                LinkTypes::AllContacts => {
                    validate_create_link_all_contacts(action, base_address, target_address, tag)
                }
                LinkTypes::AgentToMigrationInfo => validate_create_link_agent_to_migration_info(
                    action,
                    base_address,
                    target_address,
                ),
                LinkTypes::AllRoleGrants => {
                    validate_create_link_all_role_grants(action, base_address, target_address, tag)
                }
                LinkTypes::AllClosed => {
                    validate_create_link_all_closed(action, base_address, target_address, tag)
                }
                LinkTypes::AllBans => {
                    validate_create_link_all_bans(action, base_address, target_address, tag)
                }
                LinkTypes::AllMemberships => {
                    validate_create_link_all_memberships(action, base_address, target_address, tag)
                }
            }
        }
        FlatOp::Link(OpLink::DeleteLink {
            original_action,
            link_type,
            action,
        }) => {
            let base_address = original_action.base_address.clone();
            let target_address = original_action.target_address.clone();
            let tag = original_action.tag.clone();
            match link_type {
                LinkTypes::ConfigUpdates => validate_delete_link_config_updates(
                    action,
                    original_action,
                    base_address,
                    target_address,
                    tag,
                ),
                LinkTypes::MessageUpdates => validate_delete_link_message_updates(
                    action,
                    original_action,
                    base_address,
                    target_address,
                    tag,
                ),
                LinkTypes::AllMessages => validate_delete_link_all_messages(
                    action,
                    original_action,
                    base_address,
                    target_address,
                    tag,
                ),
                LinkTypes::ContactToContacts => validate_delete_link_contact_to_contacts(
                    action,
                    original_action,
                    base_address,
                    target_address,
                    tag,
                ),
                LinkTypes::ContactUpdates => validate_delete_link_contact_updates(
                    action,
                    original_action,
                    base_address,
                    target_address,
                    tag,
                ),
                LinkTypes::AllContacts => validate_delete_link_all_contacts(
                    action,
                    original_action,
                    base_address,
                    target_address,
                    tag,
                ),
                LinkTypes::AgentToMigrationInfo => {
                    validate_delete_link_agent_to_migration_info(action, original_action)
                }
                LinkTypes::AllRoleGrants => validate_delete_link_all_role_grants(
                    action,
                    original_action,
                    base_address,
                    target_address,
                    tag,
                ),
                LinkTypes::AllClosed => validate_delete_link_all_closed(
                    action,
                    original_action,
                    base_address,
                    target_address,
                    tag,
                ),
                LinkTypes::AllBans => validate_delete_link_all_bans(
                    action,
                    original_action,
                    base_address,
                    target_address,
                    tag,
                ),
                LinkTypes::AllMemberships => validate_delete_link_all_memberships(
                    action,
                    original_action,
                    base_address,
                    target_address,
                    tag,
                ),
            }
        }
        FlatOp::CreateRecord(store_record) => match store_record {
            OpRecord::CreateEntry { app_entry, action } => {
                let action = TypedAction {
                    header: action.header,
                    data: EntryCreationData::Create(action.data),
                };
                match app_entry {
                    EntryTypes::Config(config) => validate_create_config(action, config),
                    EntryTypes::Message(message) => validate_create_message(action, message),
                    EntryTypes::Contact(contact) => validate_create_contact(action, contact),
                    EntryTypes::MigrationInfoPrivate(info) | EntryTypes::MigrationInfoPublic(info) => {
                        validate_create_migration_info(action, info)
                    }
                    EntryTypes::RoleGrant(role_grant) => validate_create_role_grant(action, role_grant),
                    EntryTypes::Closed(closed) => validate_create_closed(action, closed),
                    EntryTypes::Ban(ban) => validate_create_ban(action, ban),
                    EntryTypes::Membership(membership) => validate_create_membership(action, membership),
                    EntryTypes::RoleEvidenceEntry(role_evidence_entry) => validate_create_role_evidence_entry(action, role_evidence_entry),
                }
            }
            OpRecord::UpdateEntry { app_entry, action } => {
                let original_action_hash = action.original_action_address.clone();
                let original_record = must_get_valid_record(original_action_hash)?;
                let original_action = match TypedAction::<EntryCreationData>::try_from(
                    original_record.action().clone(),
                ) {
                    Ok(action) => action,
                    Err(_) => {
                        return Ok(ValidateCallbackResult::Invalid(
                            "Original action for an update must be a Create or Update action"
                                .to_string(),
                        ));
                    }
                };
                let create_action = TypedAction {
                    header: action.header.clone(),
                    data: EntryCreationData::Update(action.data.clone()),
                };
                match app_entry {
                    EntryTypes::Config(config) => {
                        let result = validate_create_config(create_action, config.clone())?;
                        if let ValidateCallbackResult::Valid = result {
                            let original_config: Option<Config> = original_record
                                .entry()
                                .to_app_option()
                                .map_err(|e| wasm_error!(e))?;
                            let _original_config = match original_config {
                                Some(config) => config,
                                None => {
                                    return Ok(ValidateCallbackResult::Invalid(
                                        "The updated entry type must be the same as the original entry type"
                                            .to_string(),
                                    ));
                                }
                            };
                            validate_update_config(action, config)
                        } else {
                            Ok(result)
                        }
                    }
                    EntryTypes::Message(message) => {
                        let result = validate_create_message(create_action, message.clone())?;
                        if let ValidateCallbackResult::Valid = result {
                            let original_message: Option<Message> = original_record
                                .entry()
                                .to_app_option()
                                .map_err(|e| wasm_error!(e))?;
                            let _original_message = match original_message {
                                Some(message) => message,
                                None => {
                                    return Ok(ValidateCallbackResult::Invalid(
                                        "The updated entry type must be the same as the original entry type"
                                            .to_string(),
                                    ));
                                }
                            };
                            validate_update_message(action, original_action, message)
                        } else {
                            Ok(result)
                        }
                    }
                    EntryTypes::Contact(contact) => {
                        let result = validate_create_contact(create_action, contact.clone())?;
                        if let ValidateCallbackResult::Valid = result {
                            let original_contact: Option<Contact> = original_record
                                .entry()
                                .to_app_option()
                                .map_err(|e| wasm_error!(e))?;
                            let original_contact = match original_contact {
                                Some(contact) => contact,
                                None => {
                                    return Ok(ValidateCallbackResult::Invalid(
                                        "The updated entry type must be the same as the original entry type"
                                            .to_string(),
                                    ));
                                }
                            };
                            validate_update_contact(
                                action,
                                contact,
                                original_action,
                                original_contact,
                            )
                        } else {
                            Ok(result)
                        }
                    }
                    EntryTypes::MigrationInfoPrivate(_) | EntryTypes::MigrationInfoPublic(_) => {
                        validate_update_migration_info()
                    }
                    EntryTypes::RoleGrant(role_grant) => {
                        let result = validate_create_role_grant(create_action, role_grant.clone())?;
                        if let ValidateCallbackResult::Valid = result {
                            let original_role_grant: Option<RoleGrant> = original_record
                                .entry()
                                .to_app_option()
                                .map_err(|e| wasm_error!(e))?;
                            let original_role_grant = match original_role_grant {
                                Some(role_grant) => role_grant,
                                None => {
                                    return Ok(ValidateCallbackResult::Invalid(
                                        "The updated entry type must be the same as the original entry type"
                                            .to_string(),
                                    ));
                                }
                            };
                            validate_update_role_grant(
                                action,
                                role_grant,
                                original_action,
                                original_role_grant,
                            )
                        } else {
                            Ok(result)
                        }
                    }
                    EntryTypes::Closed(_) => Ok(ValidateCallbackResult::Invalid(
                        "Closed entries cannot be updated".to_string(),
                    )),
                    EntryTypes::Ban(_) => Ok(ValidateCallbackResult::Invalid(
                        "Ban entries cannot be updated".to_string(),
                    )),
                    EntryTypes::Membership(_) => Ok(ValidateCallbackResult::Invalid(
                        "Membership entries cannot be updated".to_string(),
                    )),
                    EntryTypes::RoleEvidenceEntry(role_evidence_entry) => {
                        let result = validate_create_role_evidence_entry(create_action, role_evidence_entry.clone())?;
                        if let ValidateCallbackResult::Valid = result {
                            let original_role_evidence_entry: Option<RoleEvidenceEntry> = original_record
                                .entry()
                                .to_app_option()
                                .map_err(|e| wasm_error!(e))?;
                            let original_role_evidence_entry = match original_role_evidence_entry {
                                Some(role_evidence_entry) => role_evidence_entry,
                                None => {
                                    return Ok(ValidateCallbackResult::Invalid(
                                        "The updated entry type must be the same as the original entry type"
                                            .to_string(),
                                    ));
                                }
                            };
                            validate_update_role_evidence_entry(
                                action,
                                role_evidence_entry,
                                original_action,
                                original_role_evidence_entry,
                            )
                        } else {
                            Ok(result)
                        }
                    }
                }
            }
            OpRecord::DeleteEntry { action } => {
                let original_action_hash = action.deletes_address.clone();
                let original_record = must_get_valid_record(original_action_hash)?;
                let original_action = match TypedAction::<EntryCreationData>::try_from(
                    original_record.action().clone(),
                ) {
                    Ok(action) => action,
                    Err(_) => {
                        return Ok(ValidateCallbackResult::Invalid(
                            "Original action for a delete must be a Create or Update action"
                                .to_string(),
                        ));
                    }
                };
                let app_entry_type = match original_action.entry_type() {
                    EntryType::App(app_entry_type) => app_entry_type.clone(),
                    _ => {
                        return Ok(ValidateCallbackResult::Valid);
                    }
                };
                let entry = match original_record.entry().as_option() {
                    Some(entry) => entry,
                    None => {
                        if original_action.entry_type().visibility().is_public() {
                            return Ok(ValidateCallbackResult::Invalid(
                                "Original record for a delete of a public entry must contain an entry"
                                    .to_string(),
                            ));
                        } else {
                            // Validators cannot see a private entry's content;
                            // only who wrote it. Today the only private type
                            // is migration info.
                            return validate_delete_migration_info(action, original_action);
                        }
                    }
                };
                let original_app_entry = match EntryTypes::deserialize_from_type(
                    app_entry_type.zome_index,
                    app_entry_type.entry_index,
                    entry,
                )? {
                    Some(app_entry) => app_entry,
                    None => {
                        return Ok(ValidateCallbackResult::Invalid(
                            "Original app entry must be one of the defined entry types for this zome"
                                .to_string(),
                        ));
                    }
                };
                match original_app_entry {
                    EntryTypes::Config(original_config) => {
                        validate_delete_config(action, original_action, original_config)
                    }
                    EntryTypes::Message(original_message) => {
                        validate_delete_message(action, original_action, original_message)
                    }
                    EntryTypes::Contact(original_contact) => {
                        validate_delete_contact(action, original_action, original_contact)
                    }
                    EntryTypes::MigrationInfoPrivate(_) | EntryTypes::MigrationInfoPublic(_) => {
                        validate_delete_migration_info(action, original_action)
                    }
                    EntryTypes::RoleGrant(original_role_grant) => {
                        validate_delete_role_grant(action, original_action, original_role_grant)
                    }
                    EntryTypes::Closed(original_closed) => {
                        validate_delete_closed(action, original_action, original_closed)
                    }
                    EntryTypes::Ban(original_ban) => {
                        validate_delete_ban(action, original_action, original_ban)
                    }
                    EntryTypes::Membership(original_membership) => {
                        validate_delete_membership(action, original_action, original_membership)
                    }
                    EntryTypes::RoleEvidenceEntry(original_role_evidence_entry) => {
                        validate_delete_role_evidence_entry(action, original_action, original_role_evidence_entry)
                    }
                }
            }
            OpRecord::CreateLink { link_type, action } => {
                let base_address = action.base_address.clone();
                let target_address = action.target_address.clone();
                let tag = action.tag.clone();
                match link_type {
                    LinkTypes::ConfigUpdates => validate_create_link_config_updates(
                        action,
                        base_address,
                        target_address,
                        tag,
                    ),
                    LinkTypes::MessageUpdates => validate_create_link_message_updates(
                        action,
                        base_address,
                        target_address,
                        tag,
                    ),
                    LinkTypes::AllMessages => {
                        validate_create_link_all_messages(action, base_address, target_address, tag)
                    }
                    LinkTypes::ContactToContacts => validate_create_link_contact_to_contacts(
                        action,
                        base_address,
                        target_address,
                        tag,
                    ),
                    LinkTypes::ContactUpdates => validate_create_link_contact_updates(
                        action,
                        base_address,
                        target_address,
                        tag,
                    ),
                    LinkTypes::AllContacts => {
                        validate_create_link_all_contacts(action, base_address, target_address, tag)
                    }
                    LinkTypes::AgentToMigrationInfo => validate_create_link_agent_to_migration_info(
                        action,
                        base_address,
                        target_address,
                    ),
                    LinkTypes::AllRoleGrants => validate_create_link_all_role_grants(
                        action,
                        base_address,
                        target_address,
                        tag,
                    ),
                    LinkTypes::AllClosed => validate_create_link_all_closed(
                        action,
                        base_address,
                        target_address,
                        tag,
                    ),
                    LinkTypes::AllBans => validate_create_link_all_bans(
                        action,
                        base_address,
                        target_address,
                        tag,
                    ),
                    LinkTypes::AllMemberships => validate_create_link_all_memberships(
                        action,
                        base_address,
                        target_address,
                        tag,
                    ),
                }
            }
            OpRecord::DeleteLink { action } => {
                let record = must_get_valid_record(action.link_add_address.clone())?;
                let create_link = match TypedAction::<CreateLinkData>::try_from(
                    record.action().clone(),
                ) {
                    Ok(create_link) => create_link,
                    Err(_) => {
                        return Ok(ValidateCallbackResult::Invalid(
                            "The action that a DeleteLink deletes must be a CreateLink"
                                .to_string(),
                        ));
                    }
                };
                let link_type = match LinkTypes::from_type(
                    create_link.zome_index,
                    create_link.link_type,
                )? {
                    Some(lt) => lt,
                    None => {
                        return Ok(ValidateCallbackResult::Valid);
                    }
                };
                let base_address = action.base_address.clone();
                let target_address = create_link.target_address.clone();
                let tag = create_link.tag.clone();
                match link_type {
                    LinkTypes::ConfigUpdates => validate_delete_link_config_updates(
                        action,
                        create_link,
                        base_address,
                        target_address,
                        tag,
                    ),
                    LinkTypes::MessageUpdates => validate_delete_link_message_updates(
                        action,
                        create_link,
                        base_address,
                        target_address,
                        tag,
                    ),
                    LinkTypes::AllMessages => validate_delete_link_all_messages(
                        action,
                        create_link,
                        base_address,
                        target_address,
                        tag,
                    ),
                    LinkTypes::ContactToContacts => validate_delete_link_contact_to_contacts(
                        action,
                        create_link,
                        base_address,
                        target_address,
                        tag,
                    ),
                    LinkTypes::ContactUpdates => validate_delete_link_contact_updates(
                        action,
                        create_link,
                        base_address,
                        target_address,
                        tag,
                    ),
                    LinkTypes::AllContacts => validate_delete_link_all_contacts(
                        action,
                        create_link,
                        base_address,
                        target_address,
                        tag,
                    ),
                    LinkTypes::AgentToMigrationInfo => {
                        validate_delete_link_agent_to_migration_info(action, create_link)
                    }
                    LinkTypes::AllRoleGrants => validate_delete_link_all_role_grants(
                        action,
                        create_link,
                        base_address,
                        target_address,
                        tag,
                    ),
                    LinkTypes::AllClosed => validate_delete_link_all_closed(
                        action,
                        create_link,
                        base_address,
                        target_address,
                        tag,
                    ),
                    LinkTypes::AllBans => validate_delete_link_all_bans(
                        action,
                        create_link,
                        base_address,
                        target_address,
                        tag,
                    ),
                    LinkTypes::AllMemberships => validate_delete_link_all_memberships(
                        action,
                        create_link,
                        base_address,
                        target_address,
                        tag,
                    ),
                }
            }
            OpRecord::CreatePrivateEntry { .. } => Ok(ValidateCallbackResult::Valid),
            // Other validators never see a private entry's content, so the
            // format check cannot run here (the author's own validation still
            // enforces it). That it is an update is visible without content.
            OpRecord::UpdatePrivateEntry { app_entry_type, .. } => match app_entry_type {
                UnitEntryTypes::MigrationInfoPrivate => validate_update_migration_info(),
                _ => Ok(ValidateCallbackResult::Valid),
            },
            OpRecord::CreateCapClaim { .. } => Ok(ValidateCallbackResult::Valid),
            OpRecord::CreateCapGrant { .. } => Ok(ValidateCallbackResult::Valid),
            OpRecord::UpdateCapClaim { .. } => Ok(ValidateCallbackResult::Valid),
            OpRecord::UpdateCapGrant { .. } => Ok(ValidateCallbackResult::Valid),
            OpRecord::Dna { .. } => Ok(ValidateCallbackResult::Valid),
            OpRecord::OpenChain { .. } => Ok(ValidateCallbackResult::Valid),
            OpRecord::CloseChain { .. } => Ok(ValidateCallbackResult::Valid),
            OpRecord::InitZomesComplete { .. } => Ok(ValidateCallbackResult::Valid),
            _ => Ok(ValidateCallbackResult::Valid),
        },
        FlatOp::AgentActivity(agent_activity) => match agent_activity {
            OpActivity::CreateAgent { agent, action } => {
                let prev = action
                    .prev_action()
                    .ok_or_else(|| {
                        wasm_error!(WasmErrorInner::Guest(
                            "expected a prior action before CreateAgent".into()
                        ))
                    })?
                    .clone();
                let previous_action = must_get_action(prev)?;
                match &previous_action.action().data {
                    ActionData::AgentValidationPkg(AgentValidationPkgData {
                        membrane_proof,
                        ..
                    }) => validate_agent_joining(agent, membrane_proof),
                    _ => Ok(ValidateCallbackResult::Invalid(
                        "The previous action for a `CreateAgent` action must be an `AgentValidationPkg`"
                            .to_string(),
                    )),
                }
            }
            _ => Ok(ValidateCallbackResult::Valid),
        },
    }
}
