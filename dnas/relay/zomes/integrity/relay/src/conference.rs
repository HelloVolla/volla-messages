use hdi::prelude::*;

// Role hierarchy for conference participants.
// Lower numeric value means higher privilege level.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum ConferenceRole {
    Host = 0,    // Full control, 1 per conference
    CoHost = 1,  // Can kick members, end conference
    Member = 2,  // Basic participant
}

impl Default for ConferenceRole {
    fn default() -> Self {
        ConferenceRole::Member
    }
}

impl ConferenceRole {
    pub fn can_act_on(&self, target: &ConferenceRole) -> bool {
        (*self as u8) < (*target as u8)
    }

    pub fn has_at_least(&self, required: ConferenceRole) -> bool {
        (*self as u8) <= (required as u8)
    }
}

#[hdk_entry_helper]
#[derive(Clone, PartialEq)]
pub struct Conference {
    pub room_id: String,
    pub creator: AgentPubKey,
    pub current_host: AgentPubKey,
    pub created_at: Timestamp,
    pub is_active: bool,
    pub max_participants: Option<u8>,
}

#[hdk_entry_helper]
#[derive(Clone, PartialEq)]
pub struct ConferenceParticipant {
    pub room_id: String,
    pub agent: AgentPubKey,
    pub role: ConferenceRole,
    pub joined_at: Timestamp,
    pub is_active: bool,
    pub conference_hash: ActionHash,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct TransferHostInput {
    pub room_id: String,
    pub new_host: AgentPubKey,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct RoleChangeInput {
    pub room_id: String,
    pub target: AgentPubKey,
    pub new_role: ConferenceRole,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct ConferenceParticipantRecord {
    pub room_id: String,
    pub agent: AgentPubKey,
    pub role: ConferenceRole,
    pub joined_at: Timestamp,
    pub is_active: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, SerializedBytes)]
pub enum CallTransport {
    WebRtc,
    Holochain,
}

impl Default for CallTransport {
    fn default() -> Self {
        CallTransport::Holochain
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize, Debug, SerializedBytes)]
pub struct ConferenceRoom {
    pub participants: Vec<AgentPubKey>,
    pub room_id: String,
    #[serde(default)]
    pub proposed_transport: CallTransport,
}

#[derive(Clone, PartialEq, Serialize, Deserialize, Debug, SerializedBytes)]
pub struct SignalPayload {
    pub room_id: String,
    pub from: AgentPubKey,
    pub to: AgentPubKey,
    pub payload_type: CallSignalType,
    pub data: String,
    pub signal_id: Option<String>,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct ConferenceRecord {
    pub room: Option<ConferenceRoom>,
    pub room_id: Option<String>,
    pub agent: Option<AgentPubKey>,
    pub signal_type: ConferenceSignalType,
    pub signal_payload: Option<SignalPayload>,
    pub ack_signal_id: Option<String>,
    pub new_role: Option<ConferenceRole>,
    pub new_host: Option<AgentPubKey>,
}

#[derive(Serialize, Deserialize, Debug)]
pub enum ConferenceSignalType {
    Invite,
    Join,
    Leave,
    Reject,
    End,
    WebRTC,
    Ack,
    RoleChanged,
    HostTransfer,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub enum CallSignalType {
    InitRequest,
    InitAccept,
    SdpData,
    MediaState,
    MediaFrame,
}

pub const ACTIVE_CALLS_PATH: &str = "active_calls";

pub fn conference_room_id(dna: &DnaHash, creator: &AgentPubKey, created_at: Timestamp) -> String {
    format!("room_{}_{}_{}", dna, creator, created_at.as_micros())
}

pub fn conference_room_path(room_id: &str) -> Path {
    Path::from(format!("conference_rooms.{}", room_id))
}

#[derive(Serialize, Deserialize, Debug, Clone, SerializedBytes)]
pub struct ActiveCallTag {
    pub members: Vec<AgentPubKey>,
}

impl ActiveCallTag {
    pub fn to_link_tag(&self) -> ExternResult<LinkTag> {
        let bytes = SerializedBytes::try_from(self.clone()).map_err(|e| wasm_error!(e))?;
        Ok(LinkTag::new(bytes.bytes().to_vec()))
    }

    pub fn from_link_tag(tag: &LinkTag) -> Option<Self> {
        ActiveCallTag::try_from(SerializedBytes::from(UnsafeBytes::from(tag.0.clone()))).ok()
    }
}

fn invalid(reason: &str) -> ExternResult<ValidateCallbackResult> {
    Ok(ValidateCallbackResult::Invalid(reason.to_string()))
}

fn must_get_conference(hash: AnyLinkableHash) -> ExternResult<Option<Conference>> {
    let Some(action_hash) = hash.into_action_hash() else {
        return Ok(None);
    };
    let record = must_get_valid_record(action_hash)?;
    record.entry().to_app_option::<Conference>().map_err(|e| wasm_error!(e))
}

pub fn validate_create_conference(
    author: &AgentPubKey,
    conference: &Conference,
    dna: &DnaHash,
) -> ExternResult<ValidateCallbackResult> {
    if conference.creator != *author || conference.current_host != *author {
        return invalid("A conference can only be created by its own creator and host");
    }
    if conference.room_id != conference_room_id(dna, author, conference.created_at) {
        return invalid("A conference's room id must be derived from its creator");
    }
    Ok(ValidateCallbackResult::Valid)
}

pub fn validate_update_conference(
    author: &AgentPubKey,
    conference: &Conference,
    original: &Conference,
) -> ExternResult<ValidateCallbackResult> {
    if *author != original.creator {
        return invalid("Only the creator of a conference can update it");
    }
    if conference.room_id != original.room_id
        || conference.creator != original.creator
        || conference.created_at != original.created_at
    {
        return invalid("A conference update cannot change its room, creator or creation time");
    }
    Ok(ValidateCallbackResult::Valid)
}

pub fn validate_create_conference_participant(
    author: &AgentPubKey,
    participant: &ConferenceParticipant,
) -> ExternResult<ValidateCallbackResult> {
    if participant.agent != *author {
        return invalid("A participant record can only be created by that participant");
    }
    Ok(ValidateCallbackResult::Valid)
}

pub fn validate_update_conference_participant(
    author: &AgentPubKey,
    participant: &ConferenceParticipant,
    original: &ConferenceParticipant,
) -> ExternResult<ValidateCallbackResult> {
    if *author != original.agent {
        return invalid("Only the participant can update their own record");
    }
    if participant.agent != original.agent
        || participant.room_id != original.room_id
        || participant.conference_hash != original.conference_hash
        || participant.role != original.role
    {
        return invalid("A participant update cannot change its agent, room, conference or role");
    }
    Ok(ValidateCallbackResult::Valid)
}

pub fn validate_create_link_active_calls(
    author: &AgentPubKey,
    base: &AnyLinkableHash,
    target: AnyLinkableHash,
    tag: &LinkTag,
) -> ExternResult<ValidateCallbackResult> {
    if *base != Path::from(ACTIVE_CALLS_PATH).path_entry_hash()?.into() {
        return invalid("Active call links must hang off the active calls path");
    }
    let Some(conference) = must_get_conference(target)? else {
        return invalid("An active call link must point to a conference");
    };
    if conference.creator != *author {
        return invalid("Only the creator of a conference can mark it as an active call");
    }
    match ActiveCallTag::from_link_tag(tag) {
        Some(t) if t.members.contains(author) => Ok(ValidateCallbackResult::Valid),
        _ => invalid("An active call link must list its members, including the creator"),
    }
}

pub fn validate_delete_link_active_calls(
    author: &AgentPubKey,
    tag: &LinkTag,
) -> ExternResult<ValidateCallbackResult> {
    match ActiveCallTag::from_link_tag(tag) {
        Some(t) if t.members.contains(author) => Ok(ValidateCallbackResult::Valid),
        _ => invalid("Only a member of a call can end it"),
    }
}

pub fn validate_link_room_participants(
    author: &AgentPubKey,
    target: &AnyLinkableHash,
) -> ExternResult<ValidateCallbackResult> {
    if target.clone().into_agent_pub_key().as_ref() != Some(author) {
        return invalid("Agents can only add or remove themselves as room participants");
    }
    Ok(ValidateCallbackResult::Valid)
}

pub fn validate_create_link_room_id_to_conference(
    author: &AgentPubKey,
    base: &AnyLinkableHash,
    target: AnyLinkableHash,
) -> ExternResult<ValidateCallbackResult> {
    let Some(conference) = must_get_conference(target)? else {
        return invalid("A room link must point to a conference");
    };
    if conference.creator != *author {
        return invalid("Only the creator of a conference can link its room");
    }
    if *base != conference_room_path(&conference.room_id).path_entry_hash()?.into() {
        return invalid("A room link must hang off the conference's own room path");
    }
    Ok(ValidateCallbackResult::Valid)
}

pub fn validate_create_link_conference_to_participants(
    author: &AgentPubKey,
    base: &AnyLinkableHash,
    target: AnyLinkableHash,
) -> ExternResult<ValidateCallbackResult> {
    let Some(action_hash) = target.into_action_hash() else {
        return invalid("A participant link must point to a participant record");
    };
    let record = must_get_valid_record(action_hash)?;
    let participant = record
        .entry()
        .to_app_option::<ConferenceParticipant>()
        .map_err(|e| wasm_error!(e))?;
    match participant {
        Some(p) if p.agent == *author && AnyLinkableHash::from(p.conference_hash.clone()) == *base => {
            Ok(ValidateCallbackResult::Valid)
        }
        _ => invalid("Agents can only link their own participant record to its conference"),
    }
}

pub fn validate_delete_link_by_author(
    author: &AgentPubKey,
    original_author: &AgentPubKey,
) -> ExternResult<ValidateCallbackResult> {
    if author != original_author {
        return invalid("Only the author of this link can delete it");
    }
    Ok(ValidateCallbackResult::Valid)
}

pub fn validate_delete_conference_record(
    author: &AgentPubKey,
    original_author: &AgentPubKey,
) -> ExternResult<ValidateCallbackResult> {
    if author != original_author {
        return invalid("Only the author of a conference record can delete it");
    }
    Ok(ValidateCallbackResult::Valid)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent(n: u8) -> AgentPubKey {
        AgentPubKey::from_raw_36(vec![n; 36])
    }

    fn dna() -> DnaHash {
        DnaHash::from_raw_36(vec![7; 36])
    }

    fn valid(r: ExternResult<ValidateCallbackResult>) -> bool {
        matches!(r, Ok(ValidateCallbackResult::Valid))
    }

    fn conference(creator: &AgentPubKey) -> Conference {
        let created_at = Timestamp::from_micros(1);
        Conference {
            room_id: conference_room_id(&dna(), creator, created_at),
            creator: creator.clone(),
            current_host: creator.clone(),
            created_at,
            is_active: true,
            max_participants: None,
        }
    }

    fn participant(agent: &AgentPubKey) -> ConferenceParticipant {
        ConferenceParticipant {
            room_id: "room".into(),
            agent: agent.clone(),
            role: ConferenceRole::Member,
            joined_at: Timestamp::from_micros(1),
            is_active: true,
            conference_hash: ActionHash::from_raw_36(vec![9; 36]),
        }
    }

    #[test]
    fn only_call_members_can_end_a_call() {
        let tag = ActiveCallTag { members: vec![agent(1), agent(2)] }.to_link_tag().unwrap();
        assert!(valid(validate_delete_link_active_calls(&agent(1), &tag)));
        assert!(valid(validate_delete_link_active_calls(&agent(2), &tag)));
        assert!(!valid(validate_delete_link_active_calls(&agent(3), &tag)));
        assert!(!valid(validate_delete_link_active_calls(&agent(1), &LinkTag::new(vec![]))));
    }

    #[test]
    fn agents_only_touch_their_own_room_link() {
        let me = agent(1);
        assert!(valid(validate_link_room_participants(&me, &me.clone().into())));
        assert!(!valid(validate_link_room_participants(&me, &agent(2).into())));
    }

    #[test]
    fn conferences_belong_to_their_creator_and_room() {
        assert!(valid(validate_create_conference(&agent(1), &conference(&agent(1)), &dna())));
        assert!(!valid(validate_create_conference(&agent(2), &conference(&agent(1)), &dna())));
        let mut squatted = conference(&agent(2));
        squatted.room_id = conference(&agent(1)).room_id;
        assert!(!valid(validate_create_conference(&agent(2), &squatted, &dna())));
    }

    #[test]
    fn participants_belong_to_their_agent() {
        assert!(valid(validate_create_conference_participant(&agent(1), &participant(&agent(1)))));
        assert!(!valid(validate_create_conference_participant(&agent(2), &participant(&agent(1)))));
    }

    #[test]
    fn only_the_creator_updates_a_conference() {
        let original = conference(&agent(1));
        let mut ended = original.clone();
        ended.is_active = false;
        assert!(valid(validate_update_conference(&agent(1), &ended, &original)));
        assert!(!valid(validate_update_conference(&agent(2), &ended, &original)));
        let mut hijacked = original.clone();
        hijacked.creator = agent(2);
        assert!(!valid(validate_update_conference(&agent(1), &hijacked, &original)));
    }

    #[test]
    fn only_the_participant_updates_their_record_and_never_its_role() {
        let p = participant(&agent(1));
        let mut left = p.clone();
        left.is_active = false;
        assert!(valid(validate_update_conference_participant(&agent(1), &left, &p)));
        assert!(!valid(validate_update_conference_participant(&agent(2), &left, &p)));
        let mut promoted = p.clone();
        promoted.role = ConferenceRole::Host;
        assert!(!valid(validate_update_conference_participant(&agent(1), &promoted, &p)));
    }

    #[test]
    fn link_deletes_need_the_original_author() {
        assert!(valid(validate_delete_link_by_author(&agent(1), &agent(1))));
        assert!(!valid(validate_delete_link_by_author(&agent(2), &agent(1))));
    }
}
