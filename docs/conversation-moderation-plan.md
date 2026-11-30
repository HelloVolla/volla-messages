# Conversation moderation: enforcement model

Covers the moderation epic (#208–#219): roles, moderator deletes, read-only
conversations, member removal, bans and closing a conversation.

## Constraint

Validation has to return the same answer on every peer, forever. `hdi` only
offers deterministic reads: `must_get_action`, `must_get_entry`,
`must_get_valid_record` and `must_get_agent_activity`. There is no
`get_links`, so validation cannot discover state it was not told about.

A write can therefore only be checked against three things:

1. the op itself, including its author and timestamp;
2. records it cites by hash;
3. the author's own chain, walked from the action's `prev_action`.

## Evidence in the write

Every role-gated write carries the `ActionHash` of the author's own grant
(`role_evidence` on `Config` and `Message`, `granter_evidence` on a Writer
`RoleGrant`, the cited grant inside a `RoleEvidenceEntry` for deletes). The
validator fetches it with `must_get_valid_record`, checks it decodes to the
expected entry type by its declared entry def (`typed_entry`), and checks it
was issued to the author. The owner (the DNA progenitor) needs no evidence.

The coordinator looks the evidence up locally and attaches it, so the UI
never sees it.

## Indexes are authenticated

Readers find grants, memberships, bans, the closed marker and the config
through links from a fixed anchor. A link may only be created by the author
of the entry it points to (`validate_create_anchor_link`). The entry's own
validation already checked that author's authority, so the link inherits it,
and nobody can add an entry they did not write to an index others read.

## Grants and revocation

Granting is idempotent: the coordinator does not create a second grant for
an agent who already has one, and revoking deletes every live grant for the
agent.

### Known limit: revoked evidence is still accepted by validation

A `Delete` is DHT state that arrives at different peers at different times,
so validation cannot ask whether the cited grant was deleted later. A
modified client can keep citing a grant after it was revoked, and validation
accepts the write. The stock client stops attaching revoked evidence as soon
as it sees the revocation. Enforcing revocation inside validation would need
grants that expire, or moving the conversation to a new network seed; both
change the architecture and are out of scope here.

## Provisioned cell

The relay role's provisioned cell is not a conversation and carries no
properties. `conversation_properties()` returns `None` for it, and every
agent counts as owner there. Conversation clone cells always carry
properties, so the branch is never taken for a conversation.

## Conversation mode

`Properties.mode` is part of the DNA hash, so every member must encode it
identically. The UI builds properties in one place
(`relayDnaProperties` in `RelayClient.ts`) and includes `mode` only when it
is not `Unmoderated`. Unmoderated conversations, old invite codes and
conversations rebuilt by the 2.0 migration all encode as
`{ created, privacy, progenitor }`, and the integrity zome reads a missing
`mode` as `Unmoderated`.

In `ModeratedReadOnly` conversations only the owner, Moderators and Writers
can post or edit; the coordinator attaches the author's grant to every
message create and update. Members who cannot post see a notice instead of
the composer.

### Known limit: roles do not survive a DNA migration

Grants live in the conversation's DHT. When a breaking upgrade rebuilds the
conversation on a new DNA, they are not carried over: Moderators and
Writers become plain members until the owner grants them again, and in a
read-only conversation they cannot post until then. Carrying them over
would mean the owner re-issuing grants from a snapshot in the migration
export; the generic `MigrationInfo` entry can carry that snapshot without
another DNA change.

## Membership and removal

Every non-owner message cites the author's `Membership` (or, in read-only
conversations, their Moderator or Writer grant).

- **Joining.** An agent may admit themselves once. `validate_create_membership`
  walks the author's own chain from the action's `prev_action` with
  `must_get_agent_activity` and rejects a second self-issued Membership.
  The walk is deterministic because it is anchored on the author's own
  chain. Membership creation happens once per agent, so the cost is paid
  once.
- **Migrated members.** The 2.0 migration rejoins conversations without
  creating a Membership. `create_message` creates it on the first post, so
  no single call site has to remember.
- **Removal.** The owner or a Moderator deletes the Membership and any role
  grants. The removed agent cannot admit themselves again with the same key;
  the coordinator reports "You were removed from this conversation".
- **Adding back.** The owner or a Moderator can issue a Membership for
  another agent (`add_member`), citing their own grant in
  `issuer_evidence`.

### Readers enforce removal

Validation still accepts a message that cites a Membership deleted later
(see the known limit above). Honest clients therefore apply removal when
they render: `get_removed_members` returns each currently removed agent with
the time of their removal, and the UI hides their messages written at or
after that time, in the conversation and in its preview. A modified client
can still publish such messages, but no stock client shows them.

A removed agent controls the timestamps on their own chain and can backdate
a message to before their removal. Holochain requires timestamps to
increase along a chain, so a message can only be backdated to after the
agent's last action, and it then appears before the removal in the history.

## Bans

Banning removes the member (Membership and role grants) and records a
`Ban`. The owner cannot be banned. Only the owner can lift a ban, and
lifting it adds the agent back as a member.

What holds, and where:

- **Same key, any conversation: enforced by validation.** A banned agent was
  removed, and an agent can admit themselves only once, so they cannot post
  again with the same key. Forking their own chain to hide the earlier
  Membership is detected by Holochain.
- **Private conversations: enforced by the owner.** A new key needs a
  membrane proof signed by the owner, and the coordinator refuses to issue
  one to a banned agent. A proof the agent already holds still passes
  genesis, but only for the banned key.
- **Public conversations: not enforceable.** Anyone can join without a
  proof, so a banned person can return with a new key. The ban dialog says
  so.

## Closing a conversation

Only the owner can close a conversation, and a Closed marker cannot be
deleted. Once an agent sees it, their coordinator refuses new messages, new
members, re-adds and invitations.

Validation cannot see the marker when it checks a message, for the same
reason it cannot see a revocation. Honest clients therefore apply the close
when they render: `get_closed_at` returns when the conversation was closed,
and the UI hides messages written after that time. History from before the
close stays visible.

### Known limit: closing does not survive a DNA migration

The marker lives in the conversation's DHT. A conversation rebuilt on a new
DNA starts open. 1.x has no Closed marker, so this cannot happen in the 2.0
migration; a later migration should carry the marker over in the export and
have the owner re-create it, and until then keep the rebuilt conversation
read-only in the UI.

## System notices

A moderation notice is a `System` message whose content is
`"<kind>:<targetAgentPubKeyB64>"`. Any member can post one, so the UI renders
the privileged text only when `verifyModerationNotice` (`ui/src/lib/utils.ts`)
finds it consistent with the conversation's validated state:

- `moderator_granted` / `moderator_revoked`: the author is the owner, and the
  target currently is / is not a Moderator.
- `member_removed`: the author is the owner or a Moderator, and the target is
  currently removed.

Anything else renders as a generic notice.

## Typed decoding

Every validator that reads a cited record decodes it by the entry def the
action declares (`typed_entry`), never by trying to deserialize raw bytes as
the expected struct. Entries are serialized by field name, so two entry
types with matching field names would otherwise decode as each other.
