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

## #219 Delete a group: Close (partial enforcement)

Close creates a permanent Closed marker, Owner-only. The coordinator refuses
create_message and create_membership once it sees one locally.

Same limitation as #218: this is enforced in the coordinator zome function,
not in validate_create_message/validate_create_membership. A deterministic
validator check would need to prove a Closed marker exists without get_links,
which has no sound answer here (same reasoning as membership and ban). A
network-isolated malicious author's own node could still create and gossip
a message or membership after close; honest validators would propagate it
since they can't reject it deterministically. History stays visible to
current members either way, since Close only gates new writes.
