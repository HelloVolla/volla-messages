use hdi::prelude::*;

#[derive(Serialize, Deserialize, Debug, Clone, SerializedBytes, PartialEq)]
pub enum MessageType {
    User,
    System,
}

#[derive(Serialize, Deserialize, Debug, SerializedBytes, Clone, PartialEq)]
pub struct File {
    pub name: String,
    pub last_modified: Timestamp,
    pub size: usize, // Size in bytes
    pub file_type: String,
    pub storage_entry_hash: EntryHash,
}

#[hdk_entry_helper]
#[derive(Clone, PartialEq)]
pub struct Message {
    pub content: String,
    pub bucket: u32,
    pub images: Vec<File>,
    pub message_type: MessageType,
    #[serde(default)]
    pub role_evidence: Option<ActionHash>,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct MessageRecord {
    pub original_action: ActionHash,
    pub signed_action: SignedActionHashed,
    pub message: Option<Message>,
}
pub fn validate_create_message(
    action: TypedAction<EntryCreationData>,
    message: Message,
) -> ExternResult<ValidateCallbackResult> {
    let read_only = crate::conversation_properties()?
        .is_some_and(|props| props.mode == crate::ConversationMode::ModeratedReadOnly);
    if !read_only {
        return Ok(ValidateCallbackResult::Valid);
    }
    crate::require_owner_moderator_or_writer(action.author(), message.role_evidence)
}
pub fn validate_update_message(
    action: TypedAction<UpdateData>,
    original_action: TypedAction<EntryCreationData>,
    _message: Message,
) -> ExternResult<ValidateCallbackResult> {
    if action.author() != original_action.author() {
        return Ok(ValidateCallbackResult::Invalid(
            "only the author of a message may edit it".to_string(),
        ));
    }
    Ok(ValidateCallbackResult::Valid)
}
pub fn validate_delete_message(
    action: TypedAction<DeleteData>,
    original_action: TypedAction<EntryCreationData>,
    _original_message: Message,
) -> ExternResult<ValidateCallbackResult> {
    if action.author() == original_action.author() {
        return Ok(ValidateCallbackResult::Valid);
    }
    crate::require_owner_or_moderator_for_delete(&action)
}
pub fn validate_create_link_message_updates(
    action: TypedAction<CreateLinkData>,
    base_address: AnyLinkableHash,
    target_address: AnyLinkableHash,
    _tag: LinkTag,
) -> ExternResult<ValidateCallbackResult> {
    if !is_message_by(base_address, action.author())? || !is_message_by(target_address, action.author())? {
        return Ok(ValidateCallbackResult::Invalid(
            "a message revision may only be linked by the author of both messages".to_string(),
        ));
    }
    Ok(ValidateCallbackResult::Valid)
}
pub fn validate_delete_link_message_updates(
    _action: TypedAction<DeleteLinkData>,
    _original_action: TypedAction<CreateLinkData>,
    _base: AnyLinkableHash,
    _target: AnyLinkableHash,
    _tag: LinkTag,
) -> ExternResult<ValidateCallbackResult> {
    Ok(
        ValidateCallbackResult::Invalid(
            String::from("MessageUpdates links cannot be deleted"),
        ),
    )
}
pub fn validate_create_link_all_messages(
    action: TypedAction<CreateLinkData>,
    _base_address: AnyLinkableHash,
    target_address: AnyLinkableHash,
    _tag: LinkTag,
) -> ExternResult<ValidateCallbackResult> {
    if !is_message_by(target_address, action.author())? {
        return Ok(ValidateCallbackResult::Invalid(
            "a message may only be indexed by its author".to_string(),
        ));
    }
    Ok(ValidateCallbackResult::Valid)
}
pub fn validate_delete_link_all_messages(
    action: TypedAction<DeleteLinkData>,
    original_action: TypedAction<CreateLinkData>,
    _base: AnyLinkableHash,
    target: AnyLinkableHash,
    _tag: LinkTag,
) -> ExternResult<ValidateCallbackResult> {
    if action.author() == original_action.author() {
        return Ok(ValidateCallbackResult::Valid);
    }
    if !directly_follows_delete_of(&action, &target)? {
        return Ok(ValidateCallbackResult::Invalid(
            "only the author of a message, or whoever just deleted it, may remove it from the index"
                .to_string(),
        ));
    }
    Ok(ValidateCallbackResult::Valid)
}

fn is_message_by(address: AnyLinkableHash, author: &AgentPubKey) -> ExternResult<bool> {
    let Some(action_hash) = address.into_action_hash() else {
        return Ok(false);
    };
    let record = must_get_valid_record(action_hash)?;
    Ok(record.action().author() == author
        && matches!(crate::typed_entry(&record)?, Some(crate::EntryTypes::Message(_))))
}

fn directly_follows_delete_of(
    action: &TypedAction<DeleteLinkData>,
    target: &AnyLinkableHash,
) -> ExternResult<bool> {
    let Some(prev_action) = action.prev_action().cloned() else {
        return Ok(false);
    };
    Ok(matches!(
        &must_get_valid_record(prev_action)?.action().data,
        ActionData::Delete(delete) if &AnyLinkableHash::from(delete.deletes_address.clone()) == target
    ))
}
