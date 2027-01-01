import { invoke } from "@tauri-apps/api/core";
import { get } from "svelte/store";
import { encodeHashToBase64, type AgentPubKeyB64, type CellId, type Record } from "@holochain/client";
import { BUCKET_RANGE_MS } from "$config";
import type { ConversationExtended, MessageFile, MessageRecord, MessageType } from "$lib/types";
import type { RelayClient } from "$store/RelayClient";
import type { ConversationStore } from "$store/ConversationStore";
import { encodeCellIdToBase64 } from "$lib/utils";
import { withArchivedCellEnabled } from "$lib/migrationExport";
import { exportImages, type ExportedConversation } from "$lib/imageExport";

/**
 * Export every conversation's message history for the next major release.
 *
 * A 2.x release cannot read this release's conductor database, so old messages
 * only survive the upgrade if they are copied out first. One file per
 * conversation, `export/history/<network seed>.json`, beside the main export.
 * 2.x matches it to the rebuilt conversation by that seed.
 *
 * Read from this device only — never the network — so it cannot stall. A
 * normal run re-reads only the last month of each conversation and keeps older
 * messages from the previous export; on Lite every read is a call into Volla
 * Cloud Services, and re-reading everything took up to a minute per run. A
 * full run, every few hours and before an in-app update, re-reads
 * everything, so edits and deletions of older messages show up too.
 */

/** Bump when the file shape changes in a way an importer has to notice. */
export const HISTORY_EXPORT_VERSION = 1;

const TAG = "[history-export]";
const BUCKET_CHUNK = 30;

/** Day buckets a normal run re-reads; older messages come from the previous export. */
const RECENT_BUCKETS = 31;

/**
 * How often a run re-reads every conversation completely. Bounds how long an
 * older message that arrives late (e.g. from a peer that was offline) stays
 * out of the export; Android has no flush before an update.
 */
const FULL_RUN_INTERVAL_MS = 6 * 60 * 60 * 1000;

export interface ExportedImage {
  name: string;
  size: number;
  type: string;
  lastModified: number;
  /** `storage_entry_hash` of the file in the file_storage zome. */
  hash: string;
}

export interface ExportedMessage {
  /** Original action hash: stable across edits, so an importer can deduplicate. */
  id: string;
  author: AgentPubKeyB64;
  /** When the message was first sent, in microseconds (Holochain timestamps). */
  timestamp: number;
  /** When it was last edited, if it was; the content is the edited version. */
  editedAt?: number;
  type: MessageType;
  content: string;
  images: ExportedImage[];
}

export interface HistoryExport {
  version: number;
  networkSeed: string;
  /** The 1.x conversation this came from. */
  cellIdB64: string;
  exportedAt: number;
  messages: ExportedMessage[];
}

function exportImage(image: MessageFile): ExportedImage {
  return {
    name: image.name,
    size: image.size,
    type: image.file_type,
    lastModified: image.last_modified,
    hash: encodeHashToBase64(image.storage_entry_hash),
  };
}

/** Timestamp of the original send, for a message that has been edited. */
async function originalTimestamp(
  relayClient: RelayClient,
  cellId: CellId,
  record: MessageRecord,
): Promise<number> {
  const original: Record | undefined = await relayClient.client.callZome({
    cell_id: cellId,
    zome_name: "relay",
    fn_name: "get_original_message",
    payload: record.original_action,
  });
  return original?.signed_action.hashed.content.timestamp ?? record.signed_action.hashed.content.timestamp;
}

/** The day bucket of a time in milliseconds, as messages are filed when sent. */
function bucketOf(conversation: ConversationExtended, timeMs: number): number {
  return Math.max(0, Math.round((timeMs - conversation.dnaProperties.created) / BUCKET_RANGE_MS));
}

/** Read the messages in the buckets from `fromBucket` up to today's. */
async function readHistory(
  relayClient: RelayClient,
  conversation: ConversationExtended,
  fromBucket: number,
): Promise<ExportedMessage[]> {
  const cellId = conversation.cellInfo.cell_id;
  const lastBucket = bucketOf(conversation, Date.now());

  const messages: ExportedMessage[] = [];
  for (let first = fromBucket; first <= lastBucket; first += BUCKET_CHUNK) {
    const buckets: number[] = [];
    for (let b = first; b <= Math.min(lastBucket, first + BUCKET_CHUNK - 1); b++) buckets.push(b);

    const records = await relayClient.getMessagesForBuckets(cellId, buckets);
    for (const record of records) {
      if (!record.message) continue;
      const latest = record.signed_action.hashed;
      const edited =
        encodeHashToBase64(latest.hash) !== encodeHashToBase64(record.original_action);

      messages.push({
        id: encodeHashToBase64(record.original_action),
        author: encodeHashToBase64(latest.content.author),
        timestamp: edited
          ? await originalTimestamp(relayClient, cellId, record)
          : latest.content.timestamp,
        editedAt: edited ? latest.content.timestamp : undefined,
        type: record.message.message_type,
        content: record.message.content,
        images: record.message.images.map(exportImage),
      });
    }
  }

  return messages.sort((a, b) => a.timestamp - b.timestamp);
}

/**
 * Re-read the recent buckets and keep the older messages from `previous`.
 *
 * The oldest re-read bucket is also kept from `previous`, in case a message's
 * bucket and timestamp round to neighbouring days; the re-read copy wins.
 * Deleting a message in that bucket or older only shows up in a full run.
 *
 * Reading nothing where `previous` has recent messages is far more likely a
 * fault than a real change, so `previous` is kept as it is then.
 */
async function readRecentHistory(
  relayClient: RelayClient,
  conversation: ConversationExtended,
  previous: ExportedMessage[],
): Promise<ExportedMessage[]> {
  const fromBucket = Math.max(0, bucketOf(conversation, Date.now()) - RECENT_BUCKETS + 1);
  const recent = await readHistory(relayClient, conversation, fromBucket);
  if (
    recent.length === 0 &&
    previous.some((m) => bucketOf(conversation, m.timestamp / 1000) > fromBucket)
  ) {
    console.warn(`${TAG} read no recent messages; keeping the previous export`);
    return previous;
  }
  const recentIds = new Set(recent.map((m) => m.id));
  const older = previous.filter(
    // Timestamps are in microseconds.
    (m) => bucketOf(conversation, m.timestamp / 1000) <= fromBucket && !recentIds.has(m.id),
  );
  return [...older, ...recent].sort((a, b) => a.timestamp - b.timestamp);
}

function parse(raw: string | null): HistoryExport | undefined {
  if (!raw) return undefined;
  try {
    const history = JSON.parse(raw) as HistoryExport;
    return Array.isArray(history?.messages) ? history : undefined;
  } catch {
    return undefined;
  }
}

/** Everything but the timestamp, to skip rewriting an unchanged file. */
function contentKey(history: HistoryExport): string {
  const { exportedAt: _exportedAt, ...rest } = history;
  return JSON.stringify(rest);
}

/** Archived conversations already read this launch; see `exportHistory`. */
const archivedReadThisLaunch = new Set<string>();

/** The run in progress, which a second caller waits for instead of starting another. */
let current: { run: Promise<void>; full: boolean } | undefined;

function lastFullRunKey(myPubKeyB64: AgentPubKeyB64): string {
  return `historyExport.lastFullRun.${myPubKeyB64}`;
}

/** Without a record (e.g. storage cleared), a full run is due. */
function isFullRunDue(myPubKeyB64: AgentPubKeyB64): boolean {
  try {
    const last = Number(localStorage.getItem(lastFullRunKey(myPubKeyB64)) ?? 0);
    // A time in the future means the clock was turned back since.
    return Date.now() - last > FULL_RUN_INTERVAL_MS || last > Date.now();
  } catch {
    return true;
  }
}

function recordFullRun(myPubKeyB64: AgentPubKeyB64): void {
  try {
    localStorage.setItem(lastFullRunKey(myPubKeyB64), String(Date.now()));
  } catch {
    // The next run is a full one again; slower, never wrong.
  }
}

/**
 * Export the history of every conversation. Never throws. A call while a run
 * is in progress returns that run, so awaiting it — as the in-app update does
 * before installing — always waits for a complete export. A full run asked for
 * during a normal one starts when that one ends.
 *
 * `full` re-reads every message; otherwise only the last month is re-read,
 * unless a full run is due anyway.
 *
 * Archived conversations are disabled cells and have to be enabled briefly to
 * be read, which is visible, so each is read at most once per launch, and only
 * in a full run: they receive nothing while archived.
 */
export function exportHistory(
  relayClient: RelayClient,
  conversationStore: ConversationStore,
  myPubKeyB64: AgentPubKeyB64,
  options: { full?: boolean } = {},
): Promise<void> {
  const full = options.full === true || isFullRunDue(myPubKeyB64);
  if (current && (current.full || !full)) return current.run;

  const before = current?.run ?? Promise.resolve();
  const run = before
    .then(() => runExportHistory(relayClient, conversationStore, myPubKeyB64, full))
    .finally(() => {
      if (current?.run === run) current = undefined;
    });
  current = { run, full };
  return run;
}

async function runExportHistory(
  relayClient: RelayClient,
  conversationStore: ConversationStore,
  myPubKeyB64: AgentPubKeyB64,
  full: boolean,
): Promise<void> {
  const started = performance.now();
  let written = 0;
  let unchanged = 0;
  let messages = 0;
  let failed = 0;
  // Conversations whose previous export was kept because reading looked faulty.
  let kept = 0;

  // What is on disk for every conversation after this run, for the image
  // export: a conversation not re-read this time still has its images.
  const onDisk: ExportedConversation[] = [];

  try {
    const conversations = Object.values(get(conversationStore).data) as ConversationExtended[];
    for (const conversation of conversations) {
      const cellIdB64 = encodeCellIdToBase64(conversation.cellInfo.cell_id);
      const seed = conversation.cellInfo.dna_modifiers.network_seed;
      const archived = !conversation.cellInfo.enabled;
      const keep = (history?: HistoryExport) => {
        if (history) onDisk.push({ conversation, cellIdB64, seed, archived, messages: history.messages });
      };

      try {
        const previous = parse(
          await invoke<string | null>("read_history_export", { seed, agent: myPubKeyB64 }),
        );

        if (archived && (archivedReadThisLaunch.has(cellIdB64) || (previous && !full))) {
          keep(previous);
          continue;
        }

        const read = () =>
          full || !previous
            ? readHistory(relayClient, conversation, 0)
            : readRecentHistory(relayClient, conversation, previous.messages);
        const history: HistoryExport = {
          version: HISTORY_EXPORT_VERSION,
          networkSeed: seed,
          cellIdB64,
          exportedAt: Date.now(),
          messages: archived
            ? await withArchivedCellEnabled(
                relayClient,
                conversation.cellInfo.cell_id,
                cellIdB64,
                myPubKeyB64,
                read,
              )
            : await read(),
        };
        if (archived) archivedReadThisLaunch.add(cellIdB64);

        // Reading nothing where there used to be messages is far more likely
        // a fault (a conversation that failed to load) than a real change.
        if (history.messages.length === 0 && (previous?.messages.length ?? 0) > 0) {
          console.warn(`${TAG} read no messages for ${seed}; keeping the previous export`);
          kept++;
          keep(previous);
          continue;
        }
        messages += history.messages.length;
        keep(history);
        if (previous && contentKey(previous) === contentKey(history)) {
          unchanged++;
          continue;
        }

        await invoke("write_history_export", {
          seed,
          contents: JSON.stringify(history),
          agent: myPubKeyB64,
        });
        written++;
      } catch (e) {
        failed++;
        const message = e instanceof Error ? e.message : JSON.stringify(e);
        console.error(`${TAG} could not export ${seed}: ${message}`);
      }
    }

    if (full && failed === 0 && kept === 0) recordFullRun(myPubKeyB64);

    // Warn level: the release log drops webview info-level output.
    console.warn(
      `${TAG} done (${full ? "full" : "last month"}): ${messages} messages; ` +
        `${written} file(s) written, ${unchanged} unchanged, ` +
        `${failed} failed, in ${((performance.now() - started) / 1000).toFixed(1)} s`,
    );

    await exportImages(relayClient, onDisk, myPubKeyB64);
  } catch (e) {
    const message = e instanceof Error ? e.message : JSON.stringify(e);
    console.error(`${TAG} failed: ${message}`);
  }
}
