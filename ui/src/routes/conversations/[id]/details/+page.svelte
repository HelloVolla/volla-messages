<script lang="ts">
  import { getContext, onDestroy, onMount } from "svelte";
  import { type AgentPubKeyB64, decodeHashFromBase64 } from "@holochain/client";
  import { page } from "$app/stores";
  import Header from "$lib/Header.svelte";
  import SvgIcon from "$lib/SvgIcon.svelte";
  import { t } from "$translations";
  import { ConversationMode, Privacy } from "$lib/types";
  import { goto } from "$app/navigation";
  import toast from "svelte-french-toast";
  import ButtonsCopyShareInline from "$lib/ButtonsCopyShareInline.svelte";
  import TitleInput from "./TitleInput.svelte";
  import DialogConfirm from "$lib/DialogConfirm.svelte";
  import ButtonIconBare from "$lib/ButtonIconBare.svelte";
  import InputImageAvatar from "$lib/InputImageAvatar.svelte";
  import { deriveCellConversationStore, type ConversationStore } from "$store/ConversationStore";
  import {
    deriveCellMergedProfileContactInviteStore,
    type MergedProfileContactInviteStore,
  } from "$store/MergedProfileContactInviteStore";
  import MemberListItem from "./MemberListItem.svelte";
  import PrivateConversationImage from "../PrivateConversationImage.svelte";
  import { type CellProfileStore } from "$store/ProfileStore";
  import {
    type ConversationTitleStore,
    deriveCellConversationTitleStore,
  } from "$store/ConversationTitleStore";
  import {
    deriveCellMergedProfileContactInviteJoinedStore,
    deriveCellMergedProfileContactInviteUnjoinedStore,
    type MergedProfileContactInviteJoinedStore,
    type MergedProfileContactInviteUnjoinedStore,
  } from "$store/MergedProfileContactInviteJoinedStore";
  import {
    deriveCellConversationMessageStore,
    type ConversationMessageStore,
  } from "$store/ConversationMessageStore";
  import type { RelayClient } from "$store/RelayClient";
  import type { Writable } from "svelte/store";

  const conversationStore = getContext<{ getStore: () => ConversationStore }>(
    "conversationStore",
  ).getStore();
  const relayClient = getContext<{ getClient: () => RelayClient }>("relayClient").getClient();
  const onlinePeers = getContext<{ getStore: () => Writable<Set<AgentPubKeyB64>> }>(
    "onlinePeers",
  ).getStore();
  const mergedProfileContactInviteStore = getContext<{
    getStore: () => MergedProfileContactInviteStore;
  }>("mergedProfileContactInviteStore").getStore();
  const myPubKeyB64 = getContext<{ getMyPubKeyB64: () => AgentPubKeyB64 }>(
    "myPubKey",
  ).getMyPubKeyB64();
  const provisionedRelayCellProfileStore = getContext<{
    getProvisionedRelayCellProfileStore: () => CellProfileStore;
  }>("profileStore").getProvisionedRelayCellProfileStore();
  const conversationTitleStore = getContext<{
    getStore: () => ConversationTitleStore;
  }>("conversationTitleStore").getStore();
  const mergedProfileContactInviteJoinedStore = getContext<{
    getStore: () => MergedProfileContactInviteJoinedStore;
  }>("mergedProfileContactInviteJoinedStore").getStore();
  const mergedProfileContactInviteUnjoinedStore = getContext<{
    getStore: () => MergedProfileContactInviteUnjoinedStore;
  }>("mergedProfileContactInviteUnjoinedStore").getStore();
  const conversationMessageStore = getContext<{
    getStore: () => ConversationMessageStore;
  }>("conversationMessageStore").getStore();

  let conversation = deriveCellConversationStore(conversationStore, $page.params.id);
  let messages = deriveCellConversationMessageStore(conversationMessageStore, $page.params.id);
  let conversationTitle = deriveCellConversationTitleStore(conversationTitleStore, $page.params.id);
  let mergedProfileContact = deriveCellMergedProfileContactInviteStore(
    mergedProfileContactInviteStore,
    $page.params.id,
    myPubKeyB64,
  );
  let joined = deriveCellMergedProfileContactInviteJoinedStore(
    mergedProfileContactInviteJoinedStore,
    $page.params.id,
  );
  let unjoined = deriveCellMergedProfileContactInviteUnjoinedStore(
    mergedProfileContactInviteUnjoinedStore,
    $page.params.id,
  );

  $: myProfile = $provisionedRelayCellProfileStore.data[myPubKeyB64];
  $: invitationTitle =
    $joined.count <= 2
      ? `${myProfile.profile.nickname}`
      : `${myProfile.profile.nickname} + ${$mergedProfileContact.count - 1}`;

  // used for editing Group conversation details
  let image = $conversation.config?.image || "";
  let title = $conversationTitle || "";
  let editingTitle = false;

  $: iAmProgenitor = myPubKeyB64 === $conversation.dnaProperties.progenitor;
  $: iAmModerator = $conversation.moderators.includes(myPubKeyB64);
  $: readOnly = $conversation.dnaProperties.mode === ConversationMode.ModeratedReadOnly;

  let pingInterval: ReturnType<typeof setInterval>;

  const pingParticipants = () => {
    onlinePeers.set(new Set());
    const agents = $joined.list
      .map(([key]) => key)
      .filter((key) => key !== myPubKeyB64)
      .map((key) => decodeHashFromBase64(key));
    if (agents.length === 0) return;
    relayClient
      .pingAgents($conversation.cellInfo.cell_id, agents)
      .catch((e) => console.warn("Ping failed:", e));
  };

  onMount(() => {
    pingParticipants();
    pingInterval = setInterval(pingParticipants, 10_000);
  });

  onDestroy(() => {
    clearInterval(pingInterval);
  });

  const saveTitle = async (newTitle: string) => {
    conversation.updateConfig({ title: newTitle.trim(), image });
    title = newTitle.trim();
    editingTitle = false;
  };

  const saveImage = async (newImage: string) => {
    conversation.updateConfig({
      title: $conversationTitle || "",
      image: newImage,
    });
    image = newImage;
  };

  const toggleWriter = async (agentPubKeyB64: AgentPubKeyB64) => {
    try {
      if ($conversation.writers.includes(agentPubKeyB64)) {
        await conversation.revokeWriter(agentPubKeyB64);
      } else {
        await conversation.grantWriter(agentPubKeyB64);
      }
    } catch (e) {
      console.error("Failed to change writer role", e);
      toast.error($t("common.error_updating_writer"));
    }
  };

  let showCloseDialog = false;
  let closing = false;

  const closeConversation = async () => {
    closing = true;
    try {
      await conversation.closeConversation();
    } catch (e) {
      console.error("Failed to close conversation", e);
      toast.error($t("common.error_closing_conversation"));
    }
    closing = false;
    showCloseDialog = false;
  };

  let banTarget: AgentPubKeyB64 | undefined;
  let showBanDialog = false;
  let banning = false;

  const banMember = async () => {
    if (!banTarget) return;
    banning = true;
    try {
      await conversation.banMember(banTarget);
    } catch (e) {
      console.error("Failed to ban member", e);
      toast.error($t("common.error_banning_member"));
    }
    banning = false;
    showBanDialog = false;
  };

  const unbanMember = async (agentPubKeyB64: AgentPubKeyB64) => {
    try {
      await conversation.unbanMember(agentPubKeyB64);
    } catch (e) {
      console.error("Failed to lift ban", e);
      toast.error($t("common.error_unbanning_member"));
    }
  };

  const removeMember = async (agentPubKeyB64: AgentPubKeyB64) => {
    try {
      await conversation.removeMember(agentPubKeyB64);
    } catch (e) {
      console.error("Failed to remove member", e);
      toast.error($t("common.error_removing_member"));
      return;
    }
    try {
      await messages.sendModeratorNotice("member_removed", agentPubKeyB64);
    } catch (e) {
      console.error("Failed to send removal notice", e);
      toast.error($t("common.error_removal_notice"));
    }
  };

  const toggleModerator = async (agentPubKeyB64: AgentPubKeyB64) => {
    const revoking = $conversation.moderators.includes(agentPubKeyB64);
    try {
      if (revoking) {
        await conversation.revokeModerator(agentPubKeyB64);
      } else {
        await conversation.grantModerator(agentPubKeyB64);
      }
    } catch (e) {
      console.error("Failed to change moderator role", e);
      toast.error($t("common.error_updating_moderator"));
      return;
    }
    try {
      await messages.sendModeratorNotice(
        revoking ? "moderator_revoked" : "moderator_granted",
        agentPubKeyB64,
      );
    } catch (e) {
      console.error("Failed to send moderator notice", e);
      toast.error($t("common.error_moderator_notice"));
    }
  };
</script>

<Header backUrl={`/conversations/${$page.params.id}`}>
  <h1 slot="center" class="overflow-hidden text-ellipsis whitespace-nowrap p-4 text-center">
    {$conversationTitle}
  </h1>

  <div slot="right">
    {#if $conversation.dnaProperties.privacy === Privacy.Private && iAmProgenitor}
      <ButtonIconBare
        moreClasses="h-[24px] w-[24px]"
        moreClassesButton="p-4"
        icon="addPerson"
        on:click={() => goto(`/conversations/${$page.params.id}/invite`)}
      />
    {/if}
  </div>
</Header>

<div class="relative mx-auto flex w-full flex-1 flex-col items-center overflow-hidden pt-6">
  {#if $conversation.dnaProperties.privacy === Privacy.Private}
    <PrivateConversationImage cellIdB64={$page.params.id} />
  {:else}
    <InputImageAvatar value={image} on:change={(e) => saveImage(e.detail)} />
  {/if}

  <div class="flex w-full items-center justify-center space-x-2 px-4">
    {#if editingTitle}
      <TitleInput
        initialValue={title}
        on:save={(e) => saveTitle(e.detail)}
        on:cancel={() => (editingTitle = false)}
      />
    {:else}
      <h1 class="min-w-0 truncate text-2xl sm:text-3xl">
        {title}
      </h1>

      <!-- Don't let the user edit the title unless we actually have the conversation Config (with a prior user-created title) -->
      {#if $conversation.dnaProperties.privacy === Privacy.Public && $conversation.config !== undefined}
        <ButtonIconBare
          on:click={() => (editingTitle = true)}
          icon="write"
          moreClasses="text-gray-500"
        />
      {/if}
    {/if}
  </div>

  <p class="text-sm">
    {$t("common.created", { date: $conversation.dnaProperties.created })}
  </p>
  <p class="text-sm">
    {$t("common.num_members", { count: $joined.count })}
  </p>

  <div class="mx-auto flex w-full flex-col overflow-y-auto px-4">
    <ul class="mt-10 flex-1">
      {#if $conversation.dnaProperties.privacy === Privacy.Public && $conversation.publicInviteCode !== undefined}
        <li class="variant-filled-primary mb-2 flex flex-row items-center rounded-full p-2 text-xl">
          <span
            class="inline-flex h-10 w-10 shrink-0 items-center justify-center rounded-full bg-tertiary-500"
          >
            <SvgIcon icon="addPerson" moreClasses="text-primary-600" />
          </span>
          <span class="ml-2 min-w-0 flex-1 truncate text-sm font-bold sm:ml-4"
            >{$t("common.add_members")}</span
          >

          <ButtonsCopyShareInline
            text={$conversation.publicInviteCode}
            copyLabel={$t("common.copy_invite")}
            shareLabel={$t("common.share_invite_code")}
          />
        </li>
      {:else}
        {#if $unjoined.count > 0}
          <h3 class="text-md mb-2 font-light text-secondary-300">
            {$t("common.unconfirmed_invitations")}
          </h3>

          {#each $unjoined.list as [agentPubKeyB64] (agentPubKeyB64)}
            <MemberListItem cellIdB64={$page.params.id} {agentPubKeyB64}>
              {#await conversation.makePrivateInviteCode(agentPubKeyB64, invitationTitle) then res}
                <ButtonsCopyShareInline
                  text={res}
                  copyLabel={$t("common.copy_invite")}
                  shareLabel={$t("common.share_invite_code")}
                />
              {/await}
            </MemberListItem>
          {/each}
        {/if}

        <h3 class="text-md mb-2 mt-4 font-light text-secondary-300">
          {$t("common.members")}
        </h3>
      {/if}

      {#each $joined.list.filter(([key]) => !(key in $conversation.removedMembers)) as [publicKeyB64] (publicKeyB64)}
        <MemberListItem cellIdB64={$page.params.id} agentPubKeyB64={publicKeyB64}>
          {#if iAmProgenitor && publicKeyB64 !== $conversation.dnaProperties.progenitor}
            <button
              class="text-secondary-300 ml-2 shrink-0 text-xs underline"
              on:click={() => toggleModerator(publicKeyB64)}
            >
              {$conversation.moderators.includes(publicKeyB64)
                ? $t("common.remove_moderator")
                : $t("common.make_moderator")}
            </button>
          {/if}
          {#if readOnly && (iAmProgenitor || iAmModerator) && publicKeyB64 !== $conversation.dnaProperties.progenitor && !$conversation.moderators.includes(publicKeyB64)}
            <button
              class="text-secondary-300 ml-2 shrink-0 text-xs underline"
              on:click={() => toggleWriter(publicKeyB64)}
            >
              {$conversation.writers.includes(publicKeyB64)
                ? $t("common.remove_writer")
                : $t("common.make_writer")}
            </button>
          {/if}
          {#if (iAmProgenitor || (iAmModerator && !$conversation.moderators.includes(publicKeyB64))) && publicKeyB64 !== $conversation.dnaProperties.progenitor}
            <button
              class="text-secondary-300 ml-2 shrink-0 text-xs underline"
              on:click={() => removeMember(publicKeyB64)}
            >
              {$t("common.remove_member")}
            </button>
            <button
              class="text-secondary-300 ml-2 shrink-0 text-xs underline"
              on:click={() => {
                banTarget = publicKeyB64;
                showBanDialog = true;
              }}
            >
              {$t("common.ban_member")}
            </button>
          {/if}
        </MemberListItem>
      {/each}

      {#if iAmProgenitor && $conversation.banned.length > 0}
        <h3 class="text-md mb-2 mt-4 font-light text-secondary-300">
          {$t("common.banned_members")}
        </h3>
        {#each $conversation.banned as agentPubKeyB64 (agentPubKeyB64)}
          <MemberListItem cellIdB64={$page.params.id} {agentPubKeyB64}>
            <button
              class="text-secondary-300 ml-2 shrink-0 text-xs underline"
              on:click={() => unbanMember(agentPubKeyB64)}
            >
              {$t("common.unban_member")}
            </button>
          </MemberListItem>
        {/each}
      {/if}
    </ul>

    {#if iAmProgenitor && $conversation.closedAt === undefined}
      <button
        class="text-secondary-300 my-4 self-center text-xs underline"
        on:click={() => (showCloseDialog = true)}
      >
        {$t("common.close_conversation")}
      </button>
    {/if}
  </div>
</div>

<DialogConfirm
  bind:open={showBanDialog}
  title={$t("common.ban_member")}
  actionButtonLabel={$t("common.ban_member")}
  loading={banning}
  on:confirm={banMember}
>
  <p>{$t("common.ban_member_dialog_message")}</p>
</DialogConfirm>

<DialogConfirm
  bind:open={showCloseDialog}
  title={$t("common.close_conversation")}
  actionButtonLabel={$t("common.close_conversation")}
  loading={closing}
  on:confirm={closeConversation}
>
  <p>{$t("common.close_conversation_dialog_message")}</p>
</DialogConfirm>
