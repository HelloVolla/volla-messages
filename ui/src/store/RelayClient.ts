import { v4 as uuidv4 } from "uuid";
import {
  CellType,
  encodeHashToBase64,
  type AgentPubKey,
  type AppClient,
  type CellId,
  type MembraneProof,
  type AgentPubKeyB64,
  type ActionHash,
  type Record,
  type ClonedCell,
  type ProvisionedCell,
  type SignedActionHashed,
  type Link,
} from "@holochain/client";
import { EntryRecord } from "@holochain-open-dev/utils";
import { ConversationMode, type Privacy, type RelayDnaProperties } from "$lib/types";
import type {
  Config,
  Contact,
  ContactRecord,
  Invitation,
  MembraneProofData,
  MessageRecord,
  UpdateContactInput,
  Profile,
  ProfileExtended,
  BucketInput,
  CreateConversationInput,
  SendMessageInput,
  DeleteMessageInput,
  NotifyMessageDeliveryInput,
} from "$lib/types";
import { ZOME_NAME, ROLE_NAME } from "$config";
import { encodeCellIdToBase64 } from "$lib/utils";
import { profileZomeInput } from "$lib/profileZomeInput";

export function relayDnaProperties(
  created: number,
  privacy: Privacy,
  progenitor: AgentPubKey,
  mode?: ConversationMode | null,
): RelayDnaProperties {
  const properties: RelayDnaProperties = {
    created,
    privacy,
    progenitor: encodeHashToBase64(progenitor),
  };
  if (mode !== undefined && mode !== null && mode !== ConversationMode.Unmoderated) {
    properties.mode = mode;
  }
  return properties;
}

export class RelayClient {
  constructor(
    public client: AppClient,
    public provisionedRelayCellId: CellId,
  ) {}

  // Profile writes go through `profileZomeInput`: the 0.7 profiles zome takes
  // `{ input, local }`, and the zome tests use the same function.
  async createProfile(cellId: CellId, payload: Profile): Promise<Record> {
    return this.client.callZome({
      cell_id: cellId,
      zome_name: "profiles",
      fn_name: "create_profile",
      payload: profileZomeInput(payload),
    });
  }

  async updateProfile(cellId: CellId, payload: Profile): Promise<Record> {
    return this.client.callZome({
      cell_id: cellId,
      zome_name: "profiles",
      fn_name: "update_profile",
      payload: profileZomeInput(payload),
    });
  }

  async getAgentProfile(
    cellId: CellId,
    agentPubKey: AgentPubKey,
    local?: boolean,
  ): Promise<Record | undefined> {
    return this.client.callZome({
      cell_id: cellId,
      zome_name: "profiles",
      fn_name: "get_agent_profile",
      payload: { input: agentPubKey, local },
    });
  }

  async getAgentsWithProfile(cellId: CellId, local?: boolean): Promise<AgentPubKey[]> {
    return this.client.callZome({
      cell_id: cellId,
      zome_name: "profiles",
      fn_name: "get_agents_with_profile",
      payload: { input: null, local },
    });
  }

  async getAllProfiles(cellId: CellId, local: boolean): Promise<ProfileExtended[]> {
    const agentPubKeys = await this.getAgentsWithProfile(cellId, local);
    const profileExtendeds = (
      await Promise.allSettled(
        agentPubKeys.map(async (a) => {
          const record = await this.getAgentProfile(cellId, a, local);
          if (record === undefined)
            throw new Error(
              `Failed to get agent profile for cellId [${encodeCellIdToBase64(cellId)} and agent ${encodeHashToBase64(a)}`,
            );

          const profile = new EntryRecord<Profile>(record).entry;
          if (profile === undefined)
            throw new Error(
              `Failed to decode agent profile entry for cellId [${encodeCellIdToBase64(cellId)} and agent ${encodeHashToBase64(a)}`,
            );

          return {
            profile,
            publicKeyB64: encodeHashToBase64(a),
          } as ProfileExtended;
        }),
      )
    )
      .filter((p) => p.status === "fulfilled")
      .map((p) => p.value);

    return profileExtendeds;
  }

  /********* Conversations **********/
  async getRelayClonedCellInfos(): Promise<ClonedCell[]> {
    const appInfo = await this.client.appInfo();
    if (!appInfo) throw new Error("Failed to get appInfo");

    return appInfo.cell_info[ROLE_NAME].filter((c) => c.type === CellType.Cloned).map(
      (c) => c.value,
    );
  }

  async getRelayProvisionedCellInfo(): Promise<ProvisionedCell> {
    const appInfo = await this.client.appInfo();
    if (!appInfo) throw new Error("Failed to get appInfo");

    const cellInfo = appInfo.cell_info[ROLE_NAME].find((c) => c.type === CellType.Provisioned);
    if (!cellInfo) throw new Error("Provisioned relay cell not found in appInfo");

    return cellInfo.value;
  }

  async createConversation(input: CreateConversationInput): Promise<ClonedCell> {
    const modifiers = {
      network_seed: uuidv4(),
      properties: relayDnaProperties(
        new Date().getTime(),
        input.privacy,
        this.client.myPubKey,
        input.mode,
      ),
    };
    const cellInfo = await this.client.createCloneCell({
      role_name: ROLE_NAME,
      name: input.config.title,
      modifiers,
    });

    return cellInfo;
  }

  async joinConversation(invitation: Invitation): Promise<ClonedCell> {
    const modifiers = {
      network_seed: invitation.networkSeed,
      properties: relayDnaProperties(
        invitation.created,
        invitation.privacy,
        invitation.progenitor,
        invitation.mode,
      ),
    };
    const cellInfo = await this.client.createCloneCell({
      role_name: ROLE_NAME,
      name: invitation.title,
      membrane_proof: invitation.proof,
      modifiers,
    });

    return cellInfo;
  }

  public async getMessageHashes(
    cell_id: CellId,
    bucket: BucketInput,
    local?: boolean,
  ): Promise<Array<ActionHash>> {
    return this.client.callZome({
      cell_id,
      zome_name: ZOME_NAME,
      fn_name: "get_message_hashes",
      payload: { input: bucket, local },
    });
  }

  public async getMessageEntries(
    cell_id: CellId,
    hashes: Array<ActionHash>,
    local?: boolean,
  ): Promise<Array<MessageRecord>> {
    return this.client.callZome({
      cell_id,
      zome_name: ZOME_NAME,
      fn_name: "get_message_entries",
      payload: { input: hashes, local },
    });
  }

  public async getMessagesForBuckets(
    cell_id: CellId,
    buckets: Array<number>,
  ): Promise<Array<MessageRecord>> {
    const links: Array<Link> = await this.client.callZome({
      cell_id,
      zome_name: ZOME_NAME,
      fn_name: "get_message_links_for_buckets",
      payload: buckets,
    });
    const hashes = links.map((l) => l.target);
    const records = await this.getMessageEntries(cell_id, hashes, true);

    return records;
  }

  public async getNetworkDiagnostics(cell_id: CellId): Promise<any> {
    return this.client.callZome({
      cell_id,
      zome_name: ZOME_NAME,
      fn_name: "get_network_diagnostics",
      payload: null,
    });
  }

  public async getAllAgents(cell_id: CellId): Promise<{ [key: AgentPubKeyB64]: Profile }> {
    const agentsResponse: AgentPubKey[] = await this.client.callZome({
      cell_id,
      zome_name: "profiles",
      fn_name: "get_agents_with_profile",
      payload: null,
    });

    // Get profile for each AgentPubKey
    // If profile not found, exclude from results.
    const profileEntries = (
      await Promise.allSettled(
        agentsResponse.map(async (agentPubKey) => {
          const record = await this.client.callZome({
            cell_id,
            zome_name: "profiles",
            fn_name: "get_agent_profile",
            payload: agentPubKey,
          });
          const profile = new EntryRecord<Profile>(record).entry;
          if (!profile) throw new Error("Failed to get profile");

          return [encodeHashToBase64(agentPubKey), profile];
        }),
      )
    )
      .filter((p) => p.status === "fulfilled")
      .map((p) => p.value);

    return Object.fromEntries(profileEntries);
  }

  async setConfig(cell_id: CellId, config: Config): Promise<null> {
    return this.client.callZome({
      cell_id,
      zome_name: ZOME_NAME,
      fn_name: "set_config",
      payload: config,
    });
  }

  async getConfig(cell_id: CellId, local?: boolean): Promise<Config | undefined> {
    const config = await this.client.callZome({
      cell_id,
      zome_name: ZOME_NAME,
      fn_name: "get_config",
      payload: { input: null, local },
    });
    return config ? new EntryRecord<Config>(config).entry : undefined;
  }

  public async createMessage(cell_id: CellId, payload: SendMessageInput): Promise<Record> {
    return this.client.callZome({
      cell_id,
      zome_name: ZOME_NAME,
      fn_name: "create_message",
      payload,
    });
  }

  public async notifyMessageDelivery(
    cell_id: CellId,
    payload: NotifyMessageDeliveryInput,
  ): Promise<boolean> {
    return this.client.callZome({
      cell_id,
      zome_name: ZOME_NAME,
      fn_name: "notify_message_delivery",
      payload,
    });
  }

  /** Profile writes in progress, per conversation, shared by all callers. */
  private profileWrites = new Map<string, Promise<Record>>();

  /**
   * Make sure a conversation holds your profile, writing it only if a
   * local-only lookup finds none. Use this rather than
   * `setMyProfileForConversation`: create_profile accepts a second profile for
   * the same agent, and joining and the start-up repair can both reach the
   * same conversation. Concurrent calls for one conversation share one write,
   * and later calls find the written profile locally.
   */
  ensureMyProfileForConversation(cell_id: CellId): Promise<Record> {
    const key = encodeCellIdToBase64(cell_id);
    const pending = this.profileWrites.get(key);
    if (pending) return pending;

    const write = (async () => {
      const existing = await this.getAgentProfile(cell_id, this.client.myPubKey, true);
      return existing ?? (await this.setMyProfileForConversation(cell_id));
    })().finally(() => this.profileWrites.delete(key));

    this.profileWrites.set(key, write);
    return write;
  }

  async setMyProfileForConversation(cell_id: CellId): Promise<Record> {
    const record = await this.getAgentProfile(this.provisionedRelayCellId, this.client.myPubKey);
    if (!record)
      throw new Error(
        `Failed to get profile record for agent ${encodeHashToBase64(this.client.myPubKey)}`,
      );

    const profile = new EntryRecord<Profile>(record).entry;
    if (!profile)
      throw new Error(
        `Failed to decode profile entry for agent ${encodeHashToBase64(this.client.myPubKey)}`,
      );

    return this.client.callZome({
      cell_id,
      zome_name: "profiles",
      fn_name: "create_profile",
      payload: profileZomeInput(profile),
    });
  }

  public async generateMembraneProof(
    cell_id: CellId,
    forAgent: AgentPubKey,
    role: number = 0,
  ): Promise<MembraneProof> {
    const relayClonedCellInfos = await this.getRelayClonedCellInfos();
    const conversation = relayClonedCellInfos.find(
      (c) => encodeHashToBase64(c.cell_id[0]) === encodeHashToBase64(cell_id[0]),
    );
    if (conversation === undefined) throw new Error("Conversation with cell_id not found");

    const data: MembraneProofData = {
      conversation_id: conversation.dna_modifiers.network_seed,
      for_agent: forAgent,
      as_role: role,
    };
    const r = await this.client.callZome({
      cell_id,
      zome_name: ZOME_NAME,
      fn_name: "generate_membrane_proof",
      payload: data,
    });

    return r;
  }

  public async disableConversationCell(cell_id: CellId) {
    return this.client.disableCloneCell({ clone_cell_id: { type: "dna_hash", value: cell_id[0] } });
  }

  public async enableConversationCell(cell_id: CellId) {
    return this.client.enableCloneCell({ clone_cell_id: { type: "dna_hash", value: cell_id[0] } });
  }

  /**
   * Contacts
   *
   * Contacts are all stored in the original provisioned relay Cell.
   * So these functions do NOT take a CellId.
   *
   */

  public async getAllContacts(local?: boolean): Promise<ContactRecord[]> {
    return this.client.callZome({
      cell_id: this.provisionedRelayCellId,
      zome_name: ZOME_NAME,
      fn_name: "get_all_contact_entries",
      payload: { input: null, local },
    });
  }

  public async createContact(payload: Contact): Promise<Record> {
    return this.client.callZome({
      cell_id: this.provisionedRelayCellId,
      zome_name: ZOME_NAME,
      fn_name: "create_contact",
      payload,
    });
  }

  public async updateContact(payload: UpdateContactInput): Promise<Record> {
    return this.client.callZome({
      cell_id: this.provisionedRelayCellId,
      zome_name: ZOME_NAME,
      fn_name: "update_contact",
      payload,
    });
  }

  public async deleteContact(originalContactHash: ActionHash): Promise<ActionHash> {
    return this.client.callZome({
      cell_id: this.provisionedRelayCellId,
      zome_name: ZOME_NAME,
      fn_name: "delete_contact",
      payload: originalContactHash,
    });
  }

  /**
   * Delete a message
   *
   * Delete a message by its ActionHash, and get the status of the deletion.
   * Message is not actually deleted, but a delete action is created.
   *
   */

  public async deleteMessage(cellId: CellId, payload: DeleteMessageInput): Promise<Record> {
    return this.client.callZome({
      cell_id: cellId,
      zome_name: ZOME_NAME,
      fn_name: "delete_message",
      payload,
    });
  }

  public async pingAgents(cellId: CellId, agents: AgentPubKey[]): Promise<void> {
    return this.client.callZome({
      cell_id: cellId,
      zome_name: ZOME_NAME,
      fn_name: "ping_agents",
      payload: agents,
    });
  }

  public async getModerators(cellId: CellId): Promise<AgentPubKey[]> {
    return this.client.callZome({
      cell_id: cellId,
      zome_name: ZOME_NAME,
      fn_name: "get_moderators",
      payload: null,
    });
  }

  public async grantModeratorRole(cellId: CellId, agent: AgentPubKey): Promise<void> {
    return this.client.callZome({
      cell_id: cellId,
      zome_name: ZOME_NAME,
      fn_name: "grant_moderator_role",
      payload: agent,
    });
  }

  public async getMembers(cellId: CellId): Promise<AgentPubKey[]> {
    return this.client.callZome({
      cell_id: cellId,
      zome_name: ZOME_NAME,
      fn_name: "get_members",
      payload: null,
    });
  }

  public async createMembership(cellId: CellId): Promise<void> {
    return this.client.callZome({
      cell_id: cellId,
      zome_name: ZOME_NAME,
      fn_name: "create_membership",
      payload: null,
    });
  }

  public async removeMember(cellId: CellId, agent: AgentPubKey): Promise<void> {
    return this.client.callZome({
      cell_id: cellId,
      zome_name: ZOME_NAME,
      fn_name: "remove_member",
      payload: agent,
    });
  }

  public async revokeModeratorRole(cellId: CellId, agent: AgentPubKey): Promise<void> {
    return this.client.callZome({
      cell_id: cellId,
      zome_name: ZOME_NAME,
      fn_name: "revoke_moderator_role",
      payload: agent,
    });
  }

  public async getWriters(cellId: CellId): Promise<AgentPubKey[]> {
    return this.client.callZome({
      cell_id: cellId,
      zome_name: ZOME_NAME,
      fn_name: "get_writers",
      payload: null,
    });
  }

  public async grantWriterRole(cellId: CellId, agent: AgentPubKey): Promise<void> {
    return this.client.callZome({
      cell_id: cellId,
      zome_name: ZOME_NAME,
      fn_name: "grant_writer_role",
      payload: agent,
    });
  }

  public async revokeWriterRole(cellId: CellId, agent: AgentPubKey): Promise<void> {
    return this.client.callZome({
      cell_id: cellId,
      zome_name: ZOME_NAME,
      fn_name: "revoke_writer_role",
      payload: agent,
    });
  }

  public async getRemovedMembers(
    cellId: CellId,
  ): Promise<{ agent: AgentPubKey; removed_at: number }[]> {
    return this.client.callZome({
      cell_id: cellId,
      zome_name: ZOME_NAME,
      fn_name: "get_removed_members",
      payload: null,
    });
  }

  public async getBanned(cellId: CellId): Promise<AgentPubKey[]> {
    return this.client.callZome({
      cell_id: cellId,
      zome_name: ZOME_NAME,
      fn_name: "get_banned",
      payload: null,
    });
  }

  public async banMember(cellId: CellId, agent: AgentPubKey): Promise<void> {
    return this.client.callZome({
      cell_id: cellId,
      zome_name: ZOME_NAME,
      fn_name: "ban_member",
      payload: agent,
    });
  }

  public async unbanMember(cellId: CellId, agent: AgentPubKey): Promise<void> {
    return this.client.callZome({
      cell_id: cellId,
      zome_name: ZOME_NAME,
      fn_name: "unban_member",
      payload: agent,
    });
  }

  public async getClosedAt(cellId: CellId): Promise<number | null> {
    return this.client.callZome({
      cell_id: cellId,
      zome_name: ZOME_NAME,
      fn_name: "get_closed_at",
      payload: null,
    });
  }

  public async closeConversation(cellId: CellId): Promise<void> {
    return this.client.callZome({
      cell_id: cellId,
      zome_name: ZOME_NAME,
      fn_name: "close_conversation",
      payload: null,
    });
  }
}
