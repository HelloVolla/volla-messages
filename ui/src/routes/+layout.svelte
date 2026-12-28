<script lang="ts">
  import type { AgentPubKeyB64, AppClient, CellId } from "@holochain/client";
  import { AppWebsocket, CellType, encodeHashToBase64 } from "@holochain/client";
  import { writable, get, type Writable } from "svelte/store";
  import { onMount, onDestroy, setContext } from "svelte";
  import { t } from "$translations";
  import { createSignalHandler } from "$store/SignalHandler";
  import toast, { Toaster } from "svelte-french-toast";
  import { initLightDarkModeSwitcher } from "$lib/utils";
  import { RelayClient } from "$store/RelayClient";
  import AppLanding from "$lib/AppLanding.svelte";
  import { MIN_FIRST_NAME_LENGTH, ROLE_NAME, ZOME_NAME } from "$config";
  import Button from "$lib/Button.svelte";
  import ProfileSetupName from "./ProfileSetupName.svelte";
  import ProfileSetupAvatar from "./ProfileSetupAvatar.svelte";
  import { createContactStore, type ContactStore } from "$store/ContactStore";
  import {
    type CellProfileStore,
    type ProfileStore,
    createProfileStore,
    deriveCellProfileStore,
  } from "$store/ProfileStore";
  import { encodeCellIdToBase64 } from "$lib/utils";
  import {
    createMergedProfileContactInviteStore,
    type MergedProfileContactInviteStore,
  } from "$store/MergedProfileContactInviteStore";
  import { createConversationStore, type ConversationStore } from "$store/ConversationStore";
  import {
    createConversationTitleStore,
    type ConversationTitleStore,
  } from "$store/ConversationTitleStore";
  import type { CellIdB64, CreateProfileInputUI } from "$lib/types";
  import { createInviteStore, type InviteStore } from "$store/InviteStore";
  import "../app.postcss";
  import {
    type ConversationLatestMessageStore,
    createConversationLatestMessageStore,
  } from "$store/ConversationLatestMessageStore";
  import {
    type ConversationMessageStore,
    createConversationMessageStore,
  } from "$store/ConversationMessageStore";
  import {
    createMergedProfileContactInviteJoinedStore,
    createMergedProfileContactInviteUnjoinedStore,
    type MergedProfileContactInviteJoinedStore,
    type MergedProfileContactInviteUnjoinedStore,
  } from "$store/MergedProfileContactInviteJoinedStore";
  import { createFileStore, type FileStore } from "$store/FileStore";
  import { createNetworkStatsStore, type NetworkStatsStore } from "$store/NetworkStatsStore";
  import Dialog from "$lib/Dialog.svelte";
  import { exportMigrationData } from "$lib/migrationExport";
  import { exportHistory } from "$lib/historyExport";
  import UpdateBar from "$lib/UpdateBar.svelte";
  import { reportBackState } from "$lib/androidBack";
  import {
    checkForUpdate,
    dismiss,
    isDismissed,
    notifyAboutUpdate,
    type AvailableUpdate,
  } from "$lib/updateNotice";

  // Holochain client
  let client: AppClient;
  let provisionedRelayCellId: CellId;
  let provisionedRelayCellIdB64: CellIdB64;
  let myPubKeyB64: AgentPubKeyB64;

  // Frontend store singletons
  let profileStore: ProfileStore;
  let contactStore: ContactStore;
  let mergedProfileContactInviteStore: MergedProfileContactInviteStore;
  let conversationStore: ConversationStore;
  let fileStore: FileStore;
  let conversationTitleStore: ConversationTitleStore;
  let conversationMessageStore: ConversationMessageStore;
  let conversationLatestMessageStore: ConversationLatestMessageStore;
  let inviteStore: InviteStore;
  let provisionedRelayCellProfileStore: CellProfileStore;
  let mergedProfileContactInviteUnjoinedStore: MergedProfileContactInviteUnjoinedStore;
  let mergedProfileContactInviteJoinedStore: MergedProfileContactInviteJoinedStore;
  let networkStatsStore: NetworkStatsStore;
  let relayClient: RelayClient;
  let onlinePeers: Writable<Set<AgentPubKeyB64>> = writable(new Set());

  // Is the holochain client connected?
  let isClientConnected = false;
  let isClientConnectionFailed = false;

  // Are the frontend stores initialized?
  let isStoresSetup = false;

  // Has the user clicked the "create account" button?
  let isUserCreatingProfile = false;

  // Profile create data
  let profileCreateInput: CreateProfileInputUI = {
    firstName: "",
    lastName: "",
    avatar: "",
  };

  $: myProfile =
    provisionedRelayCellProfileStore && $provisionedRelayCellProfileStore.data[myPubKeyB64]
      ? $provisionedRelayCellProfileStore.data[myPubKeyB64]
      : undefined;
  $: myProfileExists = myProfile !== undefined;

  async function initHolochainClient() {
    try {
      console.log("__HC_LAUNCHER_ENV__ is", window.__HC_LAUNCHER_ENV__);

      // Connect to holochain
      client = await AppWebsocket.connect({ defaultTimeout: 30000 });

      // Call 'ping' with very long timeout
      // This should be the first zome call after the client connects,
      // as subsequent zome calls will be much faster and can use the default timeout.
      console.log("Awaiting relay cell launch");
      await client.callZome(
        {
          role_name: ROLE_NAME,
          zome_name: ZOME_NAME,
          fn_name: "ping",
          payload: null,
        },

        // 5m timeout
        5 * 60 * 1000,
      );
      const appInfo = await client.appInfo();
      if (appInfo === null) throw new Error("Failed to get appInfo");
      console.log("Relay cell ready. App Info is ", appInfo);

      // Get provisioned relay CellId
      const provisionedRelayCellInfo = appInfo.cell_info[ROLE_NAME].find(
        (c) => c.type === CellType.Provisioned,
      );
      if (provisionedRelayCellInfo === undefined)
        throw new Error("Failed to get CellInfo for cell 'relay'");
      provisionedRelayCellId = provisionedRelayCellInfo.value.cell_id;
      provisionedRelayCellIdB64 = encodeCellIdToBase64(provisionedRelayCellId);

      isClientConnected = true;
      console.log("Connected");
    } catch (e) {
      isClientConnectionFailed = true;
      console.error("Failed to init holochain", e);
      // toast.error(`${$t("common.holochain_connect_error")}: ${e}`);
      throw e;
    }
  }

  async function initStores() {
    try {
      // Setup stores
      relayClient = new RelayClient(client, provisionedRelayCellId);
      myPubKeyB64 = encodeHashToBase64(client.myPubKey);
      contactStore = createContactStore(relayClient);
      profileStore = createProfileStore(relayClient);
      provisionedRelayCellProfileStore = deriveCellProfileStore(
        profileStore,
        provisionedRelayCellIdB64,
      );
      inviteStore = createInviteStore();
      mergedProfileContactInviteStore = createMergedProfileContactInviteStore(
        profileStore,
        contactStore,
        inviteStore,
      );
      conversationStore = createConversationStore(relayClient);
      fileStore = createFileStore(relayClient);
      conversationMessageStore = createConversationMessageStore(
        relayClient,
        conversationStore,
        mergedProfileContactInviteStore,
        fileStore,
      );
      conversationLatestMessageStore = createConversationLatestMessageStore(
        conversationStore,
        conversationMessageStore,
      );
      mergedProfileContactInviteUnjoinedStore = createMergedProfileContactInviteUnjoinedStore(
        profileStore,
        inviteStore,
        mergedProfileContactInviteStore,
      );
      mergedProfileContactInviteJoinedStore = createMergedProfileContactInviteJoinedStore(
        profileStore,
        inviteStore,
        mergedProfileContactInviteStore,
      );
      conversationTitleStore = createConversationTitleStore(
        conversationStore,
        mergedProfileContactInviteStore,
        myPubKeyB64,
      );

      // Initialize network stats store
      networkStatsStore = createNetworkStatsStore(client, relayClient);
      // Only the developer network panel shows these stats, and it exists in
      // dev builds only. Release builds would otherwise poll every 30 s for
      // nothing: a DHT summary plus a full source-chain read per conversation.
      if (import.meta.env.DEV) {
        networkStatsStore.start();
      }

      // Initialize store data
      await contactStore.initialize();
      await profileStore.initialize();
      await conversationStore.initialize();
      await conversationMessageStore.initialize();

      // Initialize signal handler
      createSignalHandler(relayClient, conversationStore, conversationMessageStore, onlinePeers);

      // Background, never fatal: fill in your profile where a join left it out.
      void profileStore.repairMyConversationProfiles().catch((e) => {
        console.warn("[profile] repair failed", e);
      });

      isStoresSetup = true;
    } catch (e) {
      console.error("Failed to init stores", e);
      toast.error(`${$t("common.stores_setup_error")}: ${e}`);
    }
  }

  // Track when app was backgrounded (for detecting Android Doze scenarios)
  let lastBackgroundTime = 0;

  async function handleVisibilityChange() {
    if (document.visibilityState === "hidden") {
      lastBackgroundTime = Date.now();
      console.log(`[visibility] backgrounded at ${lastBackgroundTime}`);

      // Flush a pending export rather than leaving it to a timer that may
      // never fire — on Android the app is backgrounded rather than closed,
      // and an upgrade from here would lose whatever changed since the last
      // write.
      if (migrationExportTimer !== undefined) {
        clearTimeout(migrationExportTimer);
        migrationExportTimer = undefined;
        runMigrationExport();
      }
      if (isStoresSetup && Date.now() - lastHistoryExport > HISTORY_EXPORT_MIN_GAP_MS) {
        runHistoryExport();
      }
      return;
    }

    const now = Date.now();
    const backgroundDurationMs = now - lastBackgroundTime;
    const backgroundDurationMin = Math.round(backgroundDurationMs / 1000 / 60);
    const isLikelyDoze = backgroundDurationMs > 10 * 60 * 1000;

    if (isLikelyDoze) {
      console.log(
        `[visibility] [doze] Reloading app after ${backgroundDurationMin} minute(s) in background...`,
      );
      window.location.reload();
      return;
    }
  }

  // Collapse bursts of store updates into a single export. These stores emit
  // often — unread flags, config loads, incoming signals — and the export
  // writes a file, so it should not run per emission.
  const MIGRATION_EXPORT_COALESCE_MS = 5000;
  let migrationExportTimer: ReturnType<typeof setTimeout> | undefined;
  let migrationExportUnsubscribers: Array<() => void> = [];

  function runMigrationExport() {
    // Deliberately not awaited and never fatal: the app is fully usable
    // whether or not the export succeeds.
    void exportMigrationData(
      relayClient,
      conversationStore,
      contactStore,
      myPubKeyB64,
      get(provisionedRelayCellProfileStore).data[myPubKeyB64],
      get(profileStore).data,
    );
  }

  function scheduleMigrationExport() {
    // Absorb further changes into the already-pending run instead of
    // restarting the timer. Restarting it on every change can starve
    // indefinitely: these stores emit repeatedly while a conversation loads,
    // and if they emit faster than the delay the export would never run at
    // all — which is exactly what happened to a joining agent in testing.
    if (migrationExportTimer !== undefined) return;

    migrationExportTimer = setTimeout(() => {
      migrationExportTimer = undefined;
      runMigrationExport();
    }, MIGRATION_EXPORT_COALESCE_MS);
  }

  // Message history for the next major release. It changes with every message,
  // so it is exported on a timer and when the app is backgrounded rather than
  // on store changes. A run re-reads the last month (every 6 h everything);
  // the first one waits until the app has finished starting.
  const HISTORY_EXPORT_FIRST_DELAY_MS = 2 * 60 * 1000;
  const HISTORY_EXPORT_INTERVAL_MS = 30 * 60 * 1000;
  const HISTORY_EXPORT_MIN_GAP_MS = 5 * 60 * 1000;
  let historyExportInterval: ReturnType<typeof setInterval> | undefined;
  let lastHistoryExport = 0;

  function runHistoryExport() {
    lastHistoryExport = Date.now();
    // Not awaited and never fatal, like the main export.
    void exportHistory(relayClient, conversationStore, myPubKeyB64);
  }

  // A newer version, major or normal (see updateNotice.ts). Checked on
  // startup and every few hours; GitHub itself is asked at most once a day.
  const UPDATE_RECHECK_MS = 6 * 60 * 60 * 1000;
  let availableUpdate: AvailableUpdate | undefined;
  let updateInterval: ReturnType<typeof setInterval> | undefined;

  async function refreshUpdate() {
    const update = await checkForUpdate();
    availableUpdate = update && !isDismissed(update) ? update : undefined;
    if (availableUpdate) {
      await notifyAboutUpdate(
        availableUpdate,
        $t("common.update_notification_title", { version: availableUpdate.version }),
        availableUpdate.major
          ? $t("common.update_notification_body")
          : $t("common.update_available_notification_body"),
      );
    }
  }

  function dismissUpdate() {
    if (availableUpdate) dismiss(availableUpdate);
    availableUpdate = undefined;
  }

  /** Everything the next major release imports, written once more before it installs. */
  async function flushExports() {
    await exportMigrationData(
      relayClient,
      conversationStore,
      contactStore,
      myPubKeyB64,
      get(provisionedRelayCellProfileStore).data[myPubKeyB64],
      get(profileStore).data,
    );
    await exportHistory(relayClient, conversationStore, myPubKeyB64, { full: true });
  }

  async function setupApp() {
    initLightDarkModeSwitcher();
    await initHolochainClient();
    await initStores();
    if (!isStoresSetup) return;

    // Snapshot this account for the next major release, which starts from an
    // empty conductor and cannot read this one. Export once now, then again
    // whenever conversations or contacts change — a conversation created or
    // joined mid-session would otherwise not be recorded until the next
    // launch, and could be lost if the user upgrades before relaunching.
    runMigrationExport();
    migrationExportUnsubscribers = [
      conversationStore.subscribe(scheduleMigrationExport),
      contactStore.subscribe(scheduleMigrationExport),
      profileStore.subscribe(scheduleMigrationExport),
    ];

    setTimeout(runHistoryExport, HISTORY_EXPORT_FIRST_DELAY_MS);
    historyExportInterval = setInterval(runHistoryExport, HISTORY_EXPORT_INTERVAL_MS);

    void refreshUpdate();
    updateInterval = setInterval(refreshUpdate, UPDATE_RECHECK_MS);
  }

  onMount(async () => {
    // Before anything else: until a page takes over the back gesture, the
    // screen is top level (the profile setup, the conversation list).
    reportBackState();
    await setupApp();
    document.addEventListener("visibilitychange", handleVisibilityChange);
  });

  onDestroy(() => {
    document.removeEventListener("visibilitychange", handleVisibilityChange);
    if (migrationExportTimer !== undefined) clearTimeout(migrationExportTimer);
    if (historyExportInterval !== undefined) clearInterval(historyExportInterval);
    if (updateInterval !== undefined) clearInterval(updateInterval);
    migrationExportUnsubscribers.forEach((unsubscribe) => unsubscribe());
  });

  setContext("myPubKey", {
    getMyPubKey: () => client.myPubKey,
    getMyPubKeyB64: () => myPubKeyB64,
  });

  setContext("provisionedRelayCellId", {
    getCellId: () => provisionedRelayCellId,
    getCellIdB64: () => provisionedRelayCellIdB64,
  });

  setContext("profileStore", {
    getStore: () => profileStore,
    getProvisionedRelayCellProfileStore: () => provisionedRelayCellProfileStore,
  });

  setContext("contactStore", {
    getStore: () => contactStore,
  });

  setContext("mergedProfileContactInviteStore", {
    getStore: () => mergedProfileContactInviteStore,
  });

  setContext("mergedProfileContactInviteJoinedStore", {
    getStore: () => mergedProfileContactInviteJoinedStore,
  });

  setContext("mergedProfileContactInviteUnjoinedStore", {
    getStore: () => mergedProfileContactInviteUnjoinedStore,
  });

  setContext("conversationStore", {
    getStore: () => conversationStore,
  });

  setContext("fileStore", {
    getStore: () => fileStore,
  });

  setContext("conversationTitleStore", {
    getStore: () => conversationTitleStore,
  });

  setContext("conversationMessageStore", {
    getStore: () => conversationMessageStore,
  });

  setContext("conversationLatestMessageStore", {
    getStore: () => conversationLatestMessageStore,
  });

  setContext("inviteStore", {
    getStore: () => inviteStore,
  });

  setContext("networkStatsStore", {
    getStore: () => networkStatsStore,
  });

  setContext("onlinePeers", {
    getStore: () => onlinePeers,
  });

  setContext("relayClient", {
    getClient: () => relayClient,
  });
</script>

<div class="mx-auto flex h-screen w-full max-w-screen-lg flex-col items-center">
  {#if isClientConnected && isStoresSetup && myProfileExists}
    {#if availableUpdate}
      <UpdateBar update={availableUpdate} {flushExports} on:dismiss={dismissUpdate} />
    {/if}
    <slot />
  {:else if isClientConnected && isStoresSetup && !myProfileExists && !isUserCreatingProfile}
    <AppLanding>
      <Button
        icon="lock"
        on:click={() => (isUserCreatingProfile = true)}
        moreClasses="!font-normal"
      >
        {$t("common.create_an_account")}
      </Button>
    </AppLanding>
  {:else if isClientConnected && isStoresSetup && !myProfileExists && isUserCreatingProfile && profileCreateInput.firstName === ""}
    <ProfileSetupName bind:value={profileCreateInput} />
  {:else if isClientConnected && isStoresSetup && !myProfileExists && isUserCreatingProfile && profileCreateInput.firstName.length >= MIN_FIRST_NAME_LENGTH}
    <ProfileSetupAvatar bind:value={profileCreateInput} />
  {:else if isClientConnected && !isStoresSetup}
    <AppLanding>
      {$t("common.stores_setup")}
    </AppLanding>
  {:else}
    <AppLanding>
      {$t("common.connecting_to_holochain")}
    </AppLanding>
  {/if}
</div>

<Toaster position="bottom-end" />

<Dialog title="Failed to Connect" open={isClientConnectionFailed}>
  <p>Failed to connect to Holochain.</p>

  <div class="mt-8 flex items-center justify-center">
    <Button on:click={() => window.location.reload()}>Relaunch App</Button>
  </div>
</Dialog>
