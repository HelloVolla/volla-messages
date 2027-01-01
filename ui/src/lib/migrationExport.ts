import { invoke } from "@tauri-apps/api/core";
import { getVersion } from "@tauri-apps/api/app";
import { get } from "svelte/store";
import { Base64 } from "js-base64";
import type { AgentPubKeyB64, CellId } from "@holochain/client";
import {
  Privacy,
  type CellIdB64,
  type ConversationExtended,
  type ProfileExtended,
} from "$lib/types";
import type { RelayClient } from "$store/RelayClient";
import type { ConversationStore } from "$store/ConversationStore";
import type { ContactStore } from "$store/ContactStore";
import { encodeCellIdToBase64 } from "$lib/utils";

/**
 * Snapshot of everything a future major release needs to rebuild this account.
 *
 * Holochain 0.7 cannot read a 0.6 conductor database, and the conductor
 * directory is bucketed by major app version, so a `2.x` release starts from an
 * empty conductor. Conversation network seeds exist *only* inside the old
 * database — the frontend caches messages, titles and unread flags, but never
 * the seeds — so without this snapshot there is no way to reconstruct a
 * conversation after the upgrade.
 *
 * Writing it is handled by Rust (`write_migration_export`) so the file lands
 * beside `holochain/` rather than inside a version bucket.
 */

/** Bump when the shape changes in a way an importer has to notice. */
export const MIGRATION_EXPORT_VERSION = 1;

export interface ExportedConversation {
  cellIdB64: string;
  networkSeed: string;
  created: number;
  privacy: Privacy;
  progenitor: AgentPubKeyB64;
  title: string;

  /**
   * Base64 of the signed membrane proof envelope.
   *
   * Absent when the conversation does not need one — the integrity zome's
   * `check_agent` admits public conversations and the progenitor without a
   * proof. Also absent when it needs one that has never been readable; see
   * `conversationsMissingProof`.
   */
  membraneProofB64?: string;

  /** `false` for archived conversations, whose cell is disabled. */
  enabled: boolean;

  /** The group picture (data URL). Absent when the conversation has none. */
  image?: string;

  /**
   * Everyone else with a profile in this conversation; their names and
   * pictures are in `people`. Lets the importing release show who wrote old
   * messages before those members migrate themselves.
   */
  memberKeys?: AgentPubKeyB64[];
}

/** Another member's profile as this device last saw it. */
export interface ExportedPerson {
  nickname: string;
  firstName: string;
  lastName: string;
  avatar: string;
}

export interface ExportedContact {
  publicKeyB64: AgentPubKeyB64;
  firstName: string;
  lastName: string;
  avatar: string;
}

export interface MigrationExport {
  version: number;
  exportedAt: number;
  appVersion: string;
  agentPubKeyB64: AgentPubKeyB64;
  profile?: {
    nickname: string;
    firstName: string;
    lastName: string;
    avatar: string;
  };
  contacts: ExportedContact[];
  conversations: ExportedConversation[];

  /**
   * Profiles of the other members of all conversations, each person once
   * however many conversations they share (`memberKeys` points here).
   * Optional, like `image` and `memberKeys`: added in 1.0.6 without bumping
   * `version`, so earlier exports stay valid and the 2.0 import keeps reading.
   */
  people?: Record<AgentPubKeyB64, ExportedPerson>;

  /**
   * Conversations that need a membrane proof but have never had one readable,
   * and so cannot be re-joined automatically. Recorded rather than silently
   * dropped so the importing release can tell the user which conversations
   * need a fresh invitation.
   */
  conversationsMissingProof: string[];

  /**
   * Raw `localStorage` values, exactly as `GenericPersistedStore` wrote them
   * (base64 of msgpack), keyed by their storage key.
   *
   * These hold per-conversation state Holochain never sees: titles, unread
   * flags, invited-but-not-yet-joined agents, and the contact → 1:1
   * conversation mapping. All of them are keyed by `cellIdB64`, which changes
   * when the DNA hash changes at 0.7 — so although `localStorage` itself
   * survives the upgrade, its keys stop matching any existing cell. Captured
   * here alongside each conversation's `cellIdB64` so an importer can map them
   * onto the recreated cells via the network seed.
   *
   * Kept verbatim rather than decoded: `CONTACTS.PRIVATE_CONVERSATION` holds
   * `CellId`s (pairs of byte arrays) that do not survive a JSON round trip, and
   * copying the string means the importer decodes with the same helper.
   */
  persistedState: Record<string, string>;
}

/** `localStorage` keys carried across the upgrade. */
const PERSISTED_STATE_KEYS = [
  "CONVERSATION.TITLE",
  "CONVERSATION.UNREAD",
  "CONVERSATION.INVITED",
  "CONTACTS.PRIVATE_CONVERSATION",
];

function collectPersistedState(): Record<string, string> {
  const state: Record<string, string> = {};

  for (const key of PERSISTED_STATE_KEYS) {
    const value = localStorage.getItem(key);
    if (value !== null) state[key] = value;
  }

  return state;
}

/**
 * Does re-joining this conversation require presenting a membrane proof?
 *
 * Mirrors the first two short-circuits in the integrity zome's `check_agent`:
 * public conversations admit anyone, and the progenitor never needs an
 * invitation to their own conversation.
 */
function needsMembraneProof(
  conversation: ConversationExtended,
  myPubKeyB64: AgentPubKeyB64,
): boolean {
  return (
    conversation.dnaProperties.privacy === Privacy.Private &&
    conversation.dnaProperties.progenitor !== myPubKeyB64
  );
}

/**
 * Cells whose proof recovery has already been attempted this session.
 *
 * The export re-runs on every store change, and enabling a cell is itself a
 * store change, so without this an unrecoverable conversation would be
 * enabled and disabled in a loop.
 */
const attemptedProofRecovery = new Set<string>();

/**
 * Cells whose failed proof read has been logged this session. The read is
 * retried on every export — it starts working once the happ code is updated,
 * e.g. by a Volla Cloud Services update under Lite — but logging every retry
 * flooded the console.
 */
const reportedProofReadFailures = new Set<string>();

/** Has this session already checked for an interrupted proof read? */
let repairedPendingEnable = false;

/**
 * The export as last read or written this session, so a run does not read the
 * file again. Runs follow every store change, and on Android the file (several
 * megabytes with pictures) travels through the IPC as JSON each time.
 */
let lastExport: MigrationExport | undefined;

/**
 * Briefly enable an archived conversation to read the membrane proof its cell
 * holds, then disable it again.
 *
 * Archiving disables the clone cell, and a disabled cell cannot be zome-called,
 * so the proof is otherwise unreachable — and after upgrading there is no cell
 * left to enable, because genesis needs the proof. The conversation is visibly
 * un-archived for the duration, which is why the window is kept to a single
 * zome call and why each cell is attempted only once.
 *
 * `set_pending_enable` records the intent before enabling so an interrupted
 * run is repaired on the next launch rather than leaving the conversation
 * un-archived for good.
 */
async function recoverArchivedProof(
  relayClient: RelayClient,
  conversation: ConversationExtended,
  cellIdB64: string,
  myPubKeyB64: AgentPubKeyB64,
): Promise<string | undefined> {
  const cellId = conversation.cellInfo.cell_id;
  return withArchivedCellEnabled(relayClient, cellId, cellIdB64, myPubKeyB64, async () => {
    const proof = await relayClient.getRawMembraneProof(cellId);
    return proof ? Base64.fromUint8Array(new Uint8Array(proof)) : undefined;
  });
}

/** Serializes every temporary enable: there is one pending-enable marker. */
let archivedCellQueue: Promise<unknown> = Promise.resolve();

/**
 * Run `read` against an archived (disabled) conversation by enabling it for
 * the duration, then archiving it again.
 *
 * The intent is recorded with `set_pending_enable` first, so an interrupted
 * run is repaired on the next launch instead of leaving the conversation
 * un-archived. That marker holds one cell, so callers are queued: the proof
 * recovery and the history export must never have two cells enabled at once.
 */
export function withArchivedCellEnabled<T>(
  relayClient: RelayClient,
  cellId: CellId,
  cellIdB64: string,
  myPubKeyB64: AgentPubKeyB64,
  read: () => Promise<T>,
): Promise<T> {
  const run = async (): Promise<T> => {
    // Never archive a conversation that is not archived right now: if a caller
    // passes an active one, just read it. Checked here, inside the queue, so
    // the state cannot change between the check and the enable.
    const current = (await relayClient.getRelayClonedCellInfos()).find(
      (c) => encodeCellIdToBase64(c.cell_id) === cellIdB64,
    );
    if (current?.enabled !== false) {
      return read();
    }

    await invoke("set_pending_enable", { cell: cellIdB64, agent: myPubKeyB64 });
    try {
      await relayClient.enableConversationCell(cellId);
      return await read();
    } finally {
      // Restore the archived state even if the read failed, then drop the
      // marker only once the cell is genuinely disabled again.
      try {
        await relayClient.disableConversationCell(cellId);
        await invoke("set_pending_enable", { cell: null, agent: myPubKeyB64 });
      } catch (e) {
        console.error(
          `[migration-export] could not re-archive ${cellIdB64}; it will be repaired on next launch`,
          e,
        );
      }
    }
  };
  const result = archivedCellQueue.then(run, run);
  archivedCellQueue = result.catch(() => undefined);
  return result;
}

/**
 * Re-archive a cell left enabled by an interrupted proof read.
 */
async function repairPendingEnable(
  relayClient: RelayClient,
  conversationStore: ConversationStore,
  myPubKeyB64: AgentPubKeyB64,
): Promise<void> {
  const pending = await invoke<string | null>("get_pending_enable", { agent: myPubKeyB64 });
  if (!pending) return;

  const conversation = get(conversationStore).data[pending] as ConversationExtended | undefined;
  try {
    if (conversation) await relayClient.disableConversationCell(conversation.cellInfo.cell_id);
    await invoke("set_pending_enable", { cell: null, agent: myPubKeyB64 });
    console.log(`[migration-export] re-archived ${pending} after an interrupted proof read`);
  } catch (e) {
    console.error(`[migration-export] could not repair ${pending}`, e);
  }
}

function parseExport(raw: string): MigrationExport | undefined {
  try {
    return JSON.parse(raw) as MigrationExport;
  } catch {
    return undefined;
  }
}

/**
 * Membrane proofs captured by a previous export, keyed by `cellIdB64`.
 *
 * A proof is immutable — it lives in the `AgentValidationPkg` action at the
 * head of the source chain — so one captured on any earlier launch is still
 * valid today. Retaining them is what makes archived conversations
 * recoverable: an archived conversation is a disabled cell and cannot be
 * zome-called, but if the user ever unarchives it, that launch reads the proof
 * and every later export keeps it, even after it is archived again.
 */
function previousProofs(previous?: MigrationExport): Map<string, string> {
  const proofs = new Map<string, string>();
  if (!previous) return proofs;

  for (const conversation of previous.conversations ?? []) {
    if (conversation.membraneProofB64) {
      proofs.set(conversation.cellIdB64, conversation.membraneProofB64);
    }
  }
  return proofs;
}

/** Profiles by conversation (`cellIdB64`), then by agent, as `ProfileStore` holds them. */
export type ProfilesByConversation = Record<CellIdB64, Record<AgentPubKeyB64, ProfileExtended>>;

function toPerson(p: ProfileExtended): ExportedPerson {
  return {
    nickname: p.profile.nickname,
    firstName: p.profile.fields.firstName,
    lastName: p.profile.fields.lastName,
    avatar: p.profile.fields.avatar,
  };
}

/**
 * The group picture and members of one conversation, and the profiles of those
 * members. An archived conversation's cell is disabled, so its config and
 * profiles are not loaded; it keeps what an earlier export recorded rather
 * than enabling the cell to read them.
 */
function picturesAndMembers(
  conversation: ConversationExtended,
  cellIdB64: CellIdB64,
  myPubKeyB64: AgentPubKeyB64,
  profiles: ProfilesByConversation,
  previous: MigrationExport | undefined,
  people: Record<AgentPubKeyB64, ExportedPerson>,
): Pick<ExportedConversation, "image" | "memberKeys"> {
  const earlier = previous?.conversations?.find((c) => c.cellIdB64 === cellIdB64);
  const loaded = Object.values(profiles[cellIdB64] ?? {}).filter(
    (p) => p.publicKeyB64 !== myPubKeyB64,
  );

  let image = conversation.config?.image || undefined;
  let memberKeys: AgentPubKeyB64[] | undefined;

  if (loaded.length > 0) {
    memberKeys = loaded.map((p) => p.publicKeyB64).sort();
    for (const p of loaded) people[p.publicKeyB64] = toPerson(p);
  } else if (earlier?.memberKeys) {
    memberKeys = earlier.memberKeys;
    for (const key of memberKeys) {
      const person = previous?.people?.[key];
      if (person && !people[key]) people[key] = person;
    }
  }
  if (image === undefined && !conversation.cellInfo.enabled) {
    image = earlier?.image;
  }

  return { image, memberKeys };
}

async function collect(
  relayClient: RelayClient,
  conversationStore: ConversationStore,
  contactStore: ContactStore,
  myPubKeyB64: AgentPubKeyB64,
  myProfile?: ProfileExtended,
  previous?: MigrationExport,
  profiles: ProfilesByConversation = {},
): Promise<MigrationExport> {
  const knownProofs = previousProofs(previous);
  const conversations: ExportedConversation[] = [];
  const conversationsMissingProof: string[] = [];
  const people: Record<AgentPubKeyB64, ExportedPerson> = {};

  for (const [cellIdB64, c] of Object.entries(get(conversationStore).data)) {
    const conversation = c as ConversationExtended;
    const title = conversation.config ? conversation.config.title : conversation.cellInfo.name;
    const needsProof = needsMembraneProof(conversation, myPubKeyB64);

    let membraneProofB64: string | undefined;
    if (needsProof) {
      // Cache first: a proof is immutable, so a previously captured one is
      // authoritative and saves a zome call. This matters because the export
      // re-runs whenever conversations change, not just at launch.
      membraneProofB64 = knownProofs.get(cellIdB64);

      if (membraneProofB64 === undefined && conversation.cellInfo.enabled) {
        try {
          const proof = await relayClient.getRawMembraneProof(conversation.cellInfo.cell_id);
          if (proof) membraneProofB64 = Base64.fromUint8Array(new Uint8Array(proof));
        } catch (e) {
          if (!reportedProofReadFailures.has(cellIdB64)) {
            reportedProofReadFailures.add(cellIdB64);
            console.warn(`[migration-export] could not read membrane proof for ${title}`, e);
          }
        }
      }

      // Archived conversation with no cached proof: its cell is disabled and
      // cannot be zome-called, so enable it just long enough to read the proof.
      //
      // Archived ones only. 1.0.3 lacked this check, and its released builds
      // shipped a happ without get_raw_membrane_proof, so the read above
      // failed for every active private conversation the user had not
      // created, fell through to here, and the "re-archive afterwards" step
      // archived conversations that had never been archived.
      if (
        membraneProofB64 === undefined &&
        !conversation.cellInfo.enabled &&
        !attemptedProofRecovery.has(cellIdB64)
      ) {
        attemptedProofRecovery.add(cellIdB64);
        try {
          console.log(`[migration-export] recovering membrane proof for archived "${title}"`);
          membraneProofB64 = await recoverArchivedProof(
            relayClient,
            conversation,
            cellIdB64,
            myPubKeyB64,
          );
        } catch (e) {
          console.error(`[migration-export] proof recovery failed for ${title}`, e);
        }
      }

      if (membraneProofB64 === undefined) {
        conversationsMissingProof.push(cellIdB64);
      }
    }

    conversations.push({
      cellIdB64,
      networkSeed: conversation.cellInfo.dna_modifiers.network_seed,
      created: conversation.dnaProperties.created,
      privacy: conversation.dnaProperties.privacy,
      progenitor: conversation.dnaProperties.progenitor,
      title,
      membraneProofB64,
      enabled: conversation.cellInfo.enabled,
      ...picturesAndMembers(conversation, cellIdB64, myPubKeyB64, profiles, previous, people),
    });
  }

  const contacts: ExportedContact[] = Object.values(get(contactStore).data).map((c: any) => ({
    publicKeyB64: c.publicKeyB64,
    firstName: c.contact.first_name,
    lastName: c.contact.last_name,
    avatar: c.contact.avatar,
  }));

  return {
    version: MIGRATION_EXPORT_VERSION,
    exportedAt: Date.now(),
    appVersion: await getVersion(),
    agentPubKeyB64: myPubKeyB64,
    profile: myProfile
      ? {
          nickname: myProfile.profile.nickname,
          firstName: myProfile.profile.fields.firstName,
          lastName: myProfile.profile.fields.lastName,
          avatar: myProfile.profile.fields.avatar,
        }
      : undefined,
    contacts,
    conversations,
    people,
    conversationsMissingProof,
    persistedState: collectPersistedState(),
  };
}

/** Serialization of everything except `exportedAt`, for change detection. */
function contentKey(exported: MigrationExport): string {
  const { exportedAt: _exportedAt, ...rest } = exported;
  return JSON.stringify(rest);
}

/**
 * Would writing `next` throw away a populated export in favour of an empty one?
 *
 * This guards the one case far more likely to be a fault than a real change: a
 * launch where a store failed to load and collected nothing at all.
 *
 * A genuine decrease is deliberately allowed through. If the user leaves or
 * deletes a conversation the count drops, and refusing that write would freeze
 * the export at its previous high-water mark — including refusing newly
 * captured membrane proofs — until the count exceeded it again.
 */
function wouldDiscardEverything(next: MigrationExport, previous: MigrationExport): boolean {
  const previousHadData =
    (previous.conversations?.length ?? 0) > 0 || (previous.contacts?.length ?? 0) > 0;
  const nextHasNoData = next.conversations.length === 0 && next.contacts.length === 0;

  return previousHadData && nextHasNoData;
}

/**
 * Collect and persist the migration export. Safe to call on every launch.
 *
 * Never throws: a failed export must not stop the app from starting, since the
 * user can still send and receive messages without one.
 */
export async function exportMigrationData(
  relayClient: RelayClient,
  conversationStore: ConversationStore,
  contactStore: ContactStore,
  myPubKeyB64: AgentPubKeyB64,
  myProfile?: ProfileExtended,
  profiles?: ProfilesByConversation,
): Promise<void> {
  try {
    // Once per session, before anything else: undo an enable left behind by a
    // proof read that was interrupted last time.
    if (!repairedPendingEnable) {
      repairedPendingEnable = true;
      await repairPendingEnable(relayClient, conversationStore, myPubKeyB64);
    }

    let onDisk = lastExport;
    if (onDisk?.agentPubKeyB64 !== myPubKeyB64) {
      const previousRaw = await invoke<string | null>("read_migration_export", {
        agent: myPubKeyB64,
      });
      onDisk = previousRaw ? parseExport(previousRaw) : undefined;
    }

    // Only this agent's own export is comparable. Membrane proofs name a
    // specific agent, so inheriting them from a different one would produce
    // proofs that can never validate — and a multi-agent dev run shares this
    // app root, so a foreign export really does turn up here.
    const previous = onDisk?.agentPubKeyB64 === myPubKeyB64 ? onDisk : undefined;
    lastExport = previous;

    const next = await collect(
      relayClient,
      conversationStore,
      contactStore,
      myPubKeyB64,
      myProfile,
      previous,
      profiles,
    );

    if (previous && wouldDiscardEverything(next, previous)) {
      console.warn(
        "[migration-export] skipped: this run collected nothing but the existing export has data",
      );
      return;
    }

    // The export re-runs on every store emission, and most of those change
    // nothing it records. Compare everything except `exportedAt`, which always
    // differs, and skip writing when the content is identical.
    if (previous && contentKey(next) === contentKey(previous)) return;

    const path = await invoke<string>("write_migration_export", {
      contents: JSON.stringify(next),
      agent: myPubKeyB64,
    });
    lastExport = next;

    const withProof = next.conversations.filter((c) => c.membraneProofB64).length;
    console.log(
      `[migration-export] wrote ${next.conversations.length} conversation(s) ` +
        `(${withProof} with a membrane proof) and ${next.contacts.length} contact(s) to ${path}`,
    );
    if (next.conversationsMissingProof.length > 0) {
      console.warn(
        `[migration-export] ${next.conversationsMissingProof.length} conversation(s) still need a ` +
          `membrane proof; unarchiving them once would capture it`,
      );
    }
  } catch (e) {
    console.error("[migration-export] failed", e);
  }
}
