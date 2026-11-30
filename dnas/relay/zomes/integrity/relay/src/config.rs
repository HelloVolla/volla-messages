use hdi::prelude::*;

use crate::{require_owner_or_moderator, validate_create_anchor_link, EntryTypes};

pub const CONFIG_ANCHOR: &str = "config";

#[hdk_entry_helper]
#[derive(Clone, PartialEq)]
pub struct Config {
    pub title: String,
    pub image: String,
    pub role_evidence: Option<ActionHash>,
}
pub fn validate_create_config(
    action: TypedAction<EntryCreationData>,
    config: Config,
) -> ExternResult<ValidateCallbackResult> {
    require_owner_or_moderator(action.author(), config.role_evidence)
}
pub fn validate_update_config(
    action: TypedAction<UpdateData>,
    config: Config,
) -> ExternResult<ValidateCallbackResult> {
    require_owner_or_moderator(action.author(), config.role_evidence)
}
pub fn validate_delete_config(
    _action: TypedAction<DeleteData>,
    _original_action: TypedAction<EntryCreationData>,
    _original_config: Config,
) -> ExternResult<ValidateCallbackResult> {
    Ok(ValidateCallbackResult::Invalid(String::from("Config cannot be deleted")))
}
pub fn validate_create_link_config_updates(
    action: TypedAction<CreateLinkData>,
    base_address: AnyLinkableHash,
    target_address: AnyLinkableHash,
    _tag: LinkTag,
) -> ExternResult<ValidateCallbackResult> {
    validate_create_anchor_link(&action, CONFIG_ANCHOR, base_address, target_address, |entry| {
        matches!(entry, EntryTypes::Config(_))
    })
}
pub fn validate_delete_link_config_updates(
    _action: TypedAction<DeleteLinkData>,
    _original_action: TypedAction<CreateLinkData>,
    _base: AnyLinkableHash,
    _target: AnyLinkableHash,
    _tag: LinkTag,
) -> ExternResult<ValidateCallbackResult> {
    Ok(
        ValidateCallbackResult::Invalid(
            String::from("ConfigUpdates links cannot be deleted"),
        ),
    )
}
