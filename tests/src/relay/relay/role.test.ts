import { assert, expect, test } from "vitest";
import { randomUUID as uuidv4 } from "node:crypto";

import { runScenario, dhtSync, CallableCell, PlayerApp } from '@holochain-open-dev/tryorama';
import { AgentPubKey, encodeHashToBase64, Record } from '@holochain/client';

import { createMessage } from './common.js';

const testAppPath = process.cwd() + '/../workdir/relay.happ';
const appSource = { appBundleSource: { type: "path" as const, value: testAppPath } };

async function getRole(cell: CallableCell, agent: AgentPubKey): Promise<string> {
  return cell.callZome({
    zome_name: "relay",
    fn_name: "get_role",
    payload: { input: agent, local: true },
  });
}

async function createConversationCell(
  player: PlayerApp,
  networkSeed: string,
  progenitor: AgentPubKey,
  created: number,
  mode: "Unmoderated" | "Moderated" | "ModeratedReadOnly" = "Unmoderated",
): Promise<CallableCell> {
  const clonedCell = await player.appWs.createCloneCell({
    role_name: "relay",
    modifiers: {
      network_seed: networkSeed,
      properties: {
        created,
        privacy: "Public",
        progenitor: encodeHashToBase64(progenitor),
        ...(mode === "Unmoderated" ? {} : { mode }),
      },
    },
  });
  return {
    ...clonedCell,
    callZome: (request, timeout) =>
      player.appWs.callZome({ ...request, cell_id: clonedCell.cell_id }, timeout),
  };
}

test('progenitor resolves to Owner without any grant', async () => {
  await runScenario(async scenario => {
    const [alice] = await scenario.addPlayersWithApps([appSource]);
    const conversation = await createConversationCell(alice, uuidv4(), alice.agentPubKey, Date.now());
    const role = await getRole(conversation, alice.agentPubKey);
    assert.equal(role, "Owner");
  });
});

test('progenitor can grant Moderator, and it is visible to other agents', async () => {
  await runScenario(async scenario => {
    const [alice, bob] = await scenario.addPlayersWithApps([appSource, appSource]);
    await scenario.shareAllAgents();
    const networkSeed = uuidv4();
    const created = Date.now();
    const aliceConversation = await createConversationCell(alice, networkSeed, alice.agentPubKey, created);
    const bobConversation = await createConversationCell(bob, networkSeed, alice.agentPubKey, created);

    await aliceConversation.callZome({
      zome_name: "relay",
      fn_name: "grant_moderator_role",
      payload: bob.agentPubKey,
    });
    await dhtSync([alice, bob], aliceConversation.cell_id[0]);

    assert.equal(await getRole(bobConversation, bob.agentPubKey), "Moderator");
    assert.equal(await getRole(aliceConversation, bob.agentPubKey), "Moderator");
  });
});

test('a non-owner cannot grant Moderator', async () => {
  await runScenario(async scenario => {
    const [alice, bob, carol] = await scenario.addPlayersWithApps([appSource, appSource, appSource]);
    await scenario.shareAllAgents();
    const networkSeed = uuidv4();
    const created = Date.now();
    await createConversationCell(alice, networkSeed, alice.agentPubKey, created);
    const bobConversation = await createConversationCell(bob, networkSeed, alice.agentPubKey, created);

    await expect(
      bobConversation.callZome({
        zome_name: "relay",
        fn_name: "grant_moderator_role",
        payload: carol.agentPubKey,
      }),
    ).rejects.toThrow();
  });
});

test('the owner can revoke a Moderator grant', async () => {
  await runScenario(async scenario => {
    const [alice, bob] = await scenario.addPlayersWithApps([appSource, appSource]);
    await scenario.shareAllAgents();
    const networkSeed = uuidv4();
    const created = Date.now();
    const aliceConversation = await createConversationCell(alice, networkSeed, alice.agentPubKey, created);
    const bobConversation = await createConversationCell(bob, networkSeed, alice.agentPubKey, created);

    await aliceConversation.callZome({
      zome_name: "relay",
      fn_name: "grant_moderator_role",
      payload: bob.agentPubKey,
    });
    await dhtSync([alice, bob], aliceConversation.cell_id[0]);
    assert.equal(await getRole(aliceConversation, bob.agentPubKey), "Moderator");

    await aliceConversation.callZome({
      zome_name: "relay",
      fn_name: "revoke_moderator_role",
      payload: bob.agentPubKey,
    });
    await dhtSync([alice, bob], aliceConversation.cell_id[0]);
    assert.equal(await getRole(aliceConversation, bob.agentPubKey), "Member");
  });
});

test('granting twice then revoking once leaves no Moderator grant', async () => {
  await runScenario(async scenario => {
    const [alice, bob] = await scenario.addPlayersWithApps([appSource, appSource]);
    await scenario.shareAllAgents();
    const networkSeed = uuidv4();
    const created = Date.now();
    const aliceConversation = await createConversationCell(alice, networkSeed, alice.agentPubKey, created);
    await createConversationCell(bob, networkSeed, alice.agentPubKey, created);

    for (let i = 0; i < 2; i++) {
      await aliceConversation.callZome({
        zome_name: "relay",
        fn_name: "grant_moderator_role",
        payload: bob.agentPubKey,
      });
    }
    await aliceConversation.callZome({
      zome_name: "relay",
      fn_name: "revoke_moderator_role",
      payload: bob.agentPubKey,
    });
    await dhtSync([alice, bob], aliceConversation.cell_id[0]);
    assert.equal(await getRole(aliceConversation, bob.agentPubKey), "Member");
  });
});

test('a non-owner cannot revoke a Moderator grant', async () => {
  await runScenario(async scenario => {
    const [alice, bob, carol] = await scenario.addPlayersWithApps([appSource, appSource, appSource]);
    await scenario.shareAllAgents();
    const networkSeed = uuidv4();
    const created = Date.now();
    const aliceConversation = await createConversationCell(alice, networkSeed, alice.agentPubKey, created);
    const bobConversation = await createConversationCell(bob, networkSeed, alice.agentPubKey, created);
    const carolConversation = await createConversationCell(carol, networkSeed, alice.agentPubKey, created);

    await aliceConversation.callZome({
      zome_name: "relay",
      fn_name: "grant_moderator_role",
      payload: carol.agentPubKey,
    });
    await dhtSync([alice, bob, carol], aliceConversation.cell_id[0]);

    await expect(
      bobConversation.callZome({
        zome_name: "relay",
        fn_name: "revoke_moderator_role",
        payload: carol.agentPubKey,
      }),
    ).rejects.toThrow();
  });
});

test('a plain member cannot set_config', async () => {
  await runScenario(async scenario => {
    const [alice, bob] = await scenario.addPlayersWithApps([appSource, appSource]);
    await scenario.shareAllAgents();
    const networkSeed = uuidv4();
    const created = Date.now();
    await createConversationCell(alice, networkSeed, alice.agentPubKey, created);
    const bobConversation = await createConversationCell(bob, networkSeed, alice.agentPubKey, created);

    await expect(
      bobConversation.callZome({
        zome_name: "relay",
        fn_name: "set_config",
        payload: { title: "Renamed by a member", image: "" },
      }),
    ).rejects.toThrow();
  });
});

test('a Moderator can set_config', async () => {
  await runScenario(async scenario => {
    const [alice, bob] = await scenario.addPlayersWithApps([appSource, appSource]);
    await scenario.shareAllAgents();
    const networkSeed = uuidv4();
    const created = Date.now();
    const aliceConversation = await createConversationCell(alice, networkSeed, alice.agentPubKey, created);
    const bobConversation = await createConversationCell(bob, networkSeed, alice.agentPubKey, created);

    await aliceConversation.callZome({
      zome_name: "relay",
      fn_name: "grant_moderator_role",
      payload: bob.agentPubKey,
    });
    await dhtSync([alice, bob], aliceConversation.cell_id[0]);

    await bobConversation.callZome({
      zome_name: "relay",
      fn_name: "set_config",
      payload: { title: "Renamed by a moderator", image: "" },
    });
  });
});

test('a plain member cannot delete another agent\'s message', async () => {
  await runScenario(async scenario => {
    const [alice, bob] = await scenario.addPlayersWithApps([appSource, appSource]);
    await scenario.shareAllAgents();
    const networkSeed = uuidv4();
    const created = Date.now();
    const aliceConversation = await createConversationCell(alice, networkSeed, alice.agentPubKey, created);
    const bobConversation = await createConversationCell(bob, networkSeed, alice.agentPubKey, created);

    const message: Record = await createMessage(aliceConversation);
    await dhtSync([alice, bob], aliceConversation.cell_id[0]);

    await expect(
      bobConversation.callZome({
        zome_name: "relay",
        fn_name: "delete_message",
        payload: { original_message_hash: message.signed_action.hashed.hash, agents: [] },
      }),
    ).rejects.toThrow();
  });
});

test('a Moderator can delete another agent\'s message', async () => {
  await runScenario(async scenario => {
    const [alice, bob] = await scenario.addPlayersWithApps([appSource, appSource]);
    await scenario.shareAllAgents();
    const networkSeed = uuidv4();
    const created = Date.now();
    const aliceConversation = await createConversationCell(alice, networkSeed, alice.agentPubKey, created);
    const bobConversation = await createConversationCell(bob, networkSeed, alice.agentPubKey, created);

    const message: Record = await createMessage(aliceConversation);
    await dhtSync([alice, bob], aliceConversation.cell_id[0]);

    await aliceConversation.callZome({
      zome_name: "relay",
      fn_name: "grant_moderator_role",
      payload: bob.agentPubKey,
    });
    await dhtSync([alice, bob], aliceConversation.cell_id[0]);

    await bobConversation.callZome({
      zome_name: "relay",
      fn_name: "delete_message",
      payload: { original_message_hash: message.signed_action.hashed.hash, agents: [] },
    });
  });
});

test('a revoked Moderator can no longer delete another agent\'s message', async () => {
  await runScenario(async scenario => {
    const [alice, bob] = await scenario.addPlayersWithApps([appSource, appSource]);
    await scenario.shareAllAgents();
    const networkSeed = uuidv4();
    const created = Date.now();
    const aliceConversation = await createConversationCell(alice, networkSeed, alice.agentPubKey, created);
    const bobConversation = await createConversationCell(bob, networkSeed, alice.agentPubKey, created);

    const first: Record = await createMessage(aliceConversation);
    const second: Record = await createMessage(aliceConversation);
    await aliceConversation.callZome({
      zome_name: "relay",
      fn_name: "grant_moderator_role",
      payload: bob.agentPubKey,
    });
    await dhtSync([alice, bob], aliceConversation.cell_id[0]);

    await bobConversation.callZome({
      zome_name: "relay",
      fn_name: "delete_message",
      payload: { original_message_hash: first.signed_action.hashed.hash, agents: [] },
    });

    await aliceConversation.callZome({
      zome_name: "relay",
      fn_name: "revoke_moderator_role",
      payload: bob.agentPubKey,
    });
    await dhtSync([alice, bob], aliceConversation.cell_id[0]);

    await expect(
      bobConversation.callZome({
        zome_name: "relay",
        fn_name: "delete_message",
        payload: { original_message_hash: second.signed_action.hashed.hash, agents: [] },
      }),
    ).rejects.toThrow();
  });
});

test('a member cannot edit another agent\'s message', async () => {
  await runScenario(async scenario => {
    const [alice, bob] = await scenario.addPlayersWithApps([appSource, appSource]);
    await scenario.shareAllAgents();
    const networkSeed = uuidv4();
    const created = Date.now();
    const aliceConversation = await createConversationCell(alice, networkSeed, alice.agentPubKey, created);
    const bobConversation = await createConversationCell(bob, networkSeed, alice.agentPubKey, created);

    const message: Record = await createMessage(aliceConversation);
    await dhtSync([alice, bob], aliceConversation.cell_id[0]);

    await expect(
      bobConversation.callZome({
        zome_name: "relay",
        fn_name: "update_message",
        payload: {
          original_message_hash: message.signed_action.hashed.hash,
          previous_message_hash: message.signed_action.hashed.hash,
          updated_message: { content: "Not what Alice said", bucket: 0, images: [], message_type: "User" },
        },
      }),
    ).rejects.toThrow();
  });
});

test('get_moderators lists current grants and drops revoked ones', async () => {
  await runScenario(async scenario => {
    const [alice, bob] = await scenario.addPlayersWithApps([appSource, appSource]);
    await scenario.shareAllAgents();
    const aliceConversation = await createConversationCell(alice, uuidv4(), alice.agentPubKey, Date.now());

    assert.deepEqual(
      await aliceConversation.callZome({ zome_name: "relay", fn_name: "get_moderators", payload: null }),
      [],
    );

    await aliceConversation.callZome({
      zome_name: "relay",
      fn_name: "grant_moderator_role",
      payload: bob.agentPubKey,
    });
    const moderators: AgentPubKey[] = await aliceConversation.callZome({
      zome_name: "relay",
      fn_name: "get_moderators",
      payload: null,
    });
    assert.equal(moderators.length, 1);
    assert.equal(encodeHashToBase64(moderators[0]), encodeHashToBase64(bob.agentPubKey));

    await aliceConversation.callZome({
      zome_name: "relay",
      fn_name: "revoke_moderator_role",
      payload: bob.agentPubKey,
    });
    assert.deepEqual(
      await aliceConversation.callZome({ zome_name: "relay", fn_name: "get_moderators", payload: null }),
      [],
    );
  });
});

test('a plain member cannot post in a read-only conversation', async () => {
  await runScenario(async scenario => {
    const [alice, bob] = await scenario.addPlayersWithApps([appSource, appSource]);
    await scenario.shareAllAgents();
    const networkSeed = uuidv4();
    const created = Date.now();
    await createConversationCell(alice, networkSeed, alice.agentPubKey, created, "ModeratedReadOnly");
    const bobConversation = await createConversationCell(
      bob, networkSeed, alice.agentPubKey, created, "ModeratedReadOnly",
    );

    await expect(createMessage(bobConversation)).rejects.toThrow();
  });
});

test('a Writer can post in a read-only conversation', async () => {
  await runScenario(async scenario => {
    const [alice, bob] = await scenario.addPlayersWithApps([appSource, appSource]);
    await scenario.shareAllAgents();
    const networkSeed = uuidv4();
    const created = Date.now();
    const aliceConversation = await createConversationCell(
      alice, networkSeed, alice.agentPubKey, created, "ModeratedReadOnly",
    );
    const bobConversation = await createConversationCell(
      bob, networkSeed, alice.agentPubKey, created, "ModeratedReadOnly",
    );

    await aliceConversation.callZome({
      zome_name: "relay",
      fn_name: "grant_writer_role",
      payload: bob.agentPubKey,
    });
    await dhtSync([alice, bob], aliceConversation.cell_id[0]);

    await createMessage(bobConversation);
  });
});

test('a Writer can edit their own message in a read-only conversation', async () => {
  await runScenario(async scenario => {
    const [alice, bob] = await scenario.addPlayersWithApps([appSource, appSource]);
    await scenario.shareAllAgents();
    const networkSeed = uuidv4();
    const created = Date.now();
    const aliceConversation = await createConversationCell(
      alice, networkSeed, alice.agentPubKey, created, "ModeratedReadOnly",
    );
    const bobConversation = await createConversationCell(
      bob, networkSeed, alice.agentPubKey, created, "ModeratedReadOnly",
    );

    await aliceConversation.callZome({
      zome_name: "relay",
      fn_name: "grant_writer_role",
      payload: bob.agentPubKey,
    });
    await dhtSync([alice, bob], aliceConversation.cell_id[0]);

    const message: Record = await createMessage(bobConversation);
    await bobConversation.callZome({
      zome_name: "relay",
      fn_name: "update_message",
      payload: {
        original_message_hash: message.signed_action.hashed.hash,
        previous_message_hash: message.signed_action.hashed.hash,
        updated_message: { content: "Edited", bucket: 0, images: [], message_type: "User" },
      },
    });
  });
});

test('a non-owner non-moderator cannot grant Writer', async () => {
  await runScenario(async scenario => {
    const [alice, bob, carol] = await scenario.addPlayersWithApps([appSource, appSource, appSource]);
    await scenario.shareAllAgents();
    const networkSeed = uuidv4();
    const created = Date.now();
    await createConversationCell(alice, networkSeed, alice.agentPubKey, created, "ModeratedReadOnly");
    const bobConversation = await createConversationCell(
      bob, networkSeed, alice.agentPubKey, created, "ModeratedReadOnly",
    );

    await expect(
      bobConversation.callZome({
        zome_name: "relay",
        fn_name: "grant_writer_role",
        payload: carol.agentPubKey,
      }),
    ).rejects.toThrow();
  });
});

test('a Moderator can grant Writer, and revoking it blocks further posts', async () => {
  await runScenario(async scenario => {
    const [alice, bob, carol] = await scenario.addPlayersWithApps([appSource, appSource, appSource]);
    await scenario.shareAllAgents();
    const networkSeed = uuidv4();
    const created = Date.now();
    const aliceConversation = await createConversationCell(
      alice, networkSeed, alice.agentPubKey, created, "ModeratedReadOnly",
    );
    const bobConversation = await createConversationCell(
      bob, networkSeed, alice.agentPubKey, created, "ModeratedReadOnly",
    );
    const carolConversation = await createConversationCell(
      carol, networkSeed, alice.agentPubKey, created, "ModeratedReadOnly",
    );

    await aliceConversation.callZome({
      zome_name: "relay",
      fn_name: "grant_moderator_role",
      payload: bob.agentPubKey,
    });
    await dhtSync([alice, bob, carol], aliceConversation.cell_id[0]);

    await bobConversation.callZome({
      zome_name: "relay",
      fn_name: "grant_writer_role",
      payload: carol.agentPubKey,
    });
    await dhtSync([alice, bob, carol], aliceConversation.cell_id[0]);

    await createMessage(carolConversation);

    await bobConversation.callZome({
      zome_name: "relay",
      fn_name: "revoke_writer_role",
      payload: carol.agentPubKey,
    });
    await dhtSync([alice, bob, carol], aliceConversation.cell_id[0]);

    await expect(createMessage(carolConversation)).rejects.toThrow();
  });
});

test('an agent without a Membership, such as a migrated member, joins on their first post', async () => {
  await runScenario(async scenario => {
    const [alice, bob] = await scenario.addPlayersWithApps([appSource, appSource]);
    await scenario.shareAllAgents();
    const networkSeed = uuidv4();
    const created = Date.now();
    const aliceConversation = await createConversationCell(alice, networkSeed, alice.agentPubKey, created);
    const bobConversation = await createConversationCell(bob, networkSeed, alice.agentPubKey, created);

    await createMessage(bobConversation);
    await dhtSync([alice, bob], aliceConversation.cell_id[0]);

    const members: AgentPubKey[] = await aliceConversation.callZome({
      zome_name: "relay",
      fn_name: "get_members",
      payload: null,
    });
    assert.deepEqual(members.map(encodeHashToBase64), [encodeHashToBase64(bob.agentPubKey)]);
  });
});

test('a removed member cannot admit themselves again, but the owner can add them back', async () => {
  await runScenario(async scenario => {
    const [alice, bob] = await scenario.addPlayersWithApps([appSource, appSource]);
    await scenario.shareAllAgents();
    const networkSeed = uuidv4();
    const created = Date.now();
    const aliceConversation = await createConversationCell(alice, networkSeed, alice.agentPubKey, created);
    const bobConversation = await createConversationCell(bob, networkSeed, alice.agentPubKey, created);
    await bobConversation.callZome({ zome_name: "relay", fn_name: "create_membership", payload: null });
    await dhtSync([alice, bob], aliceConversation.cell_id[0]);

    await aliceConversation.callZome({ zome_name: "relay", fn_name: "remove_member", payload: bob.agentPubKey });
    await dhtSync([alice, bob], aliceConversation.cell_id[0]);

    await expect(
      bobConversation.callZome({ zome_name: "relay", fn_name: "create_membership", payload: null }),
    ).rejects.toThrow();
    await expect(createMessage(bobConversation)).rejects.toThrow();

    const removed: { agent: AgentPubKey; removed_at: number }[] = await aliceConversation.callZome({
      zome_name: "relay",
      fn_name: "get_removed_members",
      payload: null,
    });
    assert.deepEqual(removed.map((r) => encodeHashToBase64(r.agent)), [encodeHashToBase64(bob.agentPubKey)]);

    await aliceConversation.callZome({ zome_name: "relay", fn_name: "add_member", payload: bob.agentPubKey });
    await dhtSync([alice, bob], aliceConversation.cell_id[0]);

    await createMessage(bobConversation);
  });
});

test('removing a member blocks their further posts', async () => {
  await runScenario(async scenario => {
    const [alice, bob] = await scenario.addPlayersWithApps([appSource, appSource]);
    await scenario.shareAllAgents();
    const networkSeed = uuidv4();
    const created = Date.now();
    const aliceConversation = await createConversationCell(alice, networkSeed, alice.agentPubKey, created);
    const bobConversation = await createConversationCell(bob, networkSeed, alice.agentPubKey, created);
    await bobConversation.callZome({ zome_name: "relay", fn_name: "create_membership", payload: null });
    await dhtSync([alice, bob], aliceConversation.cell_id[0]);
    await createMessage(bobConversation);

    await aliceConversation.callZome({
      zome_name: "relay",
      fn_name: "remove_member",
      payload: bob.agentPubKey,
    });
    await dhtSync([alice, bob], aliceConversation.cell_id[0]);

    await expect(createMessage(bobConversation)).rejects.toThrow();
  });
});

test('a Moderator can remove a member, which also revokes their Writer grant', async () => {
  await runScenario(async scenario => {
    const [alice, bob, carol] = await scenario.addPlayersWithApps([appSource, appSource, appSource]);
    await scenario.shareAllAgents();
    const networkSeed = uuidv4();
    const created = Date.now();
    const aliceConversation = await createConversationCell(
      alice, networkSeed, alice.agentPubKey, created, "ModeratedReadOnly",
    );
    const bobConversation = await createConversationCell(
      bob, networkSeed, alice.agentPubKey, created, "ModeratedReadOnly",
    );
    const carolConversation = await createConversationCell(
      carol, networkSeed, alice.agentPubKey, created, "ModeratedReadOnly",
    );

    await aliceConversation.callZome({ zome_name: "relay", fn_name: "grant_moderator_role", payload: bob.agentPubKey });
    await dhtSync([alice, bob, carol], aliceConversation.cell_id[0]);
    await aliceConversation.callZome({ zome_name: "relay", fn_name: "grant_writer_role", payload: carol.agentPubKey });
    await dhtSync([alice, bob, carol], aliceConversation.cell_id[0]);
    await createMessage(carolConversation);

    await bobConversation.callZome({ zome_name: "relay", fn_name: "remove_member", payload: carol.agentPubKey });
    await dhtSync([alice, bob, carol], aliceConversation.cell_id[0]);

    await expect(createMessage(carolConversation)).rejects.toThrow();
  });
});

test('banning a member removes them and blocks their posts', async () => {
  await runScenario(async scenario => {
    const [alice, bob] = await scenario.addPlayersWithApps([appSource, appSource]);
    await scenario.shareAllAgents();
    const networkSeed = uuidv4();
    const created = Date.now();
    const aliceConversation = await createConversationCell(alice, networkSeed, alice.agentPubKey, created);
    const bobConversation = await createConversationCell(bob, networkSeed, alice.agentPubKey, created);
    await bobConversation.callZome({ zome_name: "relay", fn_name: "create_membership", payload: null });
    await dhtSync([alice, bob], aliceConversation.cell_id[0]);
    await createMessage(bobConversation);

    await aliceConversation.callZome({ zome_name: "relay", fn_name: "ban_member", payload: bob.agentPubKey });
    await dhtSync([alice, bob], aliceConversation.cell_id[0]);

    await expect(createMessage(bobConversation)).rejects.toThrow();
  });
});

test('a banned agent cannot obtain a membrane proof or rejoin', async () => {
  await runScenario(async scenario => {
    const [alice, bob] = await scenario.addPlayersWithApps([appSource, appSource]);
    await scenario.shareAllAgents();
    const networkSeed = uuidv4();
    const created = Date.now();
    const aliceConversation = await createConversationCell(alice, networkSeed, alice.agentPubKey, created);
    const bobConversation = await createConversationCell(bob, networkSeed, alice.agentPubKey, created);

    await aliceConversation.callZome({ zome_name: "relay", fn_name: "ban_member", payload: bob.agentPubKey });
    await dhtSync([alice, bob], aliceConversation.cell_id[0]);

    await expect(
      aliceConversation.callZome({
        zome_name: "relay",
        fn_name: "generate_membrane_proof",
        payload: { conversation_id: networkSeed, for_agent: bob.agentPubKey, as_role: 0 },
      }),
    ).rejects.toThrow();
    await expect(
      bobConversation.callZome({ zome_name: "relay", fn_name: "create_membership", payload: null }),
    ).rejects.toThrow();
  });
});

test('a banned agent can be unbanned by the owner', async () => {
  await runScenario(async scenario => {
    const [alice, bob] = await scenario.addPlayersWithApps([appSource, appSource]);
    await scenario.shareAllAgents();
    const networkSeed = uuidv4();
    const created = Date.now();
    const aliceConversation = await createConversationCell(alice, networkSeed, alice.agentPubKey, created);
    const bobConversation = await createConversationCell(bob, networkSeed, alice.agentPubKey, created);

    await aliceConversation.callZome({ zome_name: "relay", fn_name: "ban_member", payload: bob.agentPubKey });
    await dhtSync([alice, bob], aliceConversation.cell_id[0]);
    await aliceConversation.callZome({ zome_name: "relay", fn_name: "unban_member", payload: bob.agentPubKey });
    await dhtSync([alice, bob], aliceConversation.cell_id[0]);

    await bobConversation.callZome({ zome_name: "relay", fn_name: "create_membership", payload: null });
  });
});

test('nobody can ban the owner', async () => {
  await runScenario(async scenario => {
    const [alice, bob] = await scenario.addPlayersWithApps([appSource, appSource]);
    await scenario.shareAllAgents();
    const networkSeed = uuidv4();
    const created = Date.now();
    const aliceConversation = await createConversationCell(alice, networkSeed, alice.agentPubKey, created);
    const bobConversation = await createConversationCell(bob, networkSeed, alice.agentPubKey, created);
    await aliceConversation.callZome({ zome_name: "relay", fn_name: "grant_moderator_role", payload: bob.agentPubKey });
    await dhtSync([alice, bob], aliceConversation.cell_id[0]);

    await expect(
      bobConversation.callZome({ zome_name: "relay", fn_name: "ban_member", payload: alice.agentPubKey }),
    ).rejects.toThrow();
  });
});

test('only the owner can lift a ban, and lifting it lets the member post again', async () => {
  await runScenario(async scenario => {
    const [alice, bob, carol] = await scenario.addPlayersWithApps([appSource, appSource, appSource]);
    await scenario.shareAllAgents();
    const networkSeed = uuidv4();
    const created = Date.now();
    const aliceConversation = await createConversationCell(alice, networkSeed, alice.agentPubKey, created);
    const bobConversation = await createConversationCell(bob, networkSeed, alice.agentPubKey, created);
    const carolConversation = await createConversationCell(carol, networkSeed, alice.agentPubKey, created);
    await carolConversation.callZome({ zome_name: "relay", fn_name: "create_membership", payload: null });
    await aliceConversation.callZome({ zome_name: "relay", fn_name: "grant_moderator_role", payload: bob.agentPubKey });
    await dhtSync([alice, bob, carol], aliceConversation.cell_id[0]);

    await bobConversation.callZome({ zome_name: "relay", fn_name: "ban_member", payload: carol.agentPubKey });
    await dhtSync([alice, bob, carol], aliceConversation.cell_id[0]);
    await expect(createMessage(carolConversation)).rejects.toThrow();

    await expect(
      bobConversation.callZome({ zome_name: "relay", fn_name: "unban_member", payload: carol.agentPubKey }),
    ).rejects.toThrow("Only the conversation owner can lift a ban");

    await aliceConversation.callZome({ zome_name: "relay", fn_name: "unban_member", payload: carol.agentPubKey });
    await dhtSync([alice, bob, carol], aliceConversation.cell_id[0]);
    await createMessage(carolConversation);
  });
});

test('closing a conversation blocks new messages and new members', async () => {
  await runScenario(async scenario => {
    const [alice, bob] = await scenario.addPlayersWithApps([appSource, appSource]);
    await scenario.shareAllAgents();
    const networkSeed = uuidv4();
    const created = Date.now();
    const aliceConversation = await createConversationCell(alice, networkSeed, alice.agentPubKey, created);
    const bobConversation = await createConversationCell(bob, networkSeed, alice.agentPubKey, created);
    await bobConversation.callZome({ zome_name: "relay", fn_name: "create_membership", payload: null });
    await dhtSync([alice, bob], aliceConversation.cell_id[0]);
    await createMessage(bobConversation);

    await aliceConversation.callZome({ zome_name: "relay", fn_name: "close_conversation", payload: null });
    await dhtSync([alice, bob], aliceConversation.cell_id[0]);

    await expect(createMessage(aliceConversation)).rejects.toThrow();
    await expect(createMessage(bobConversation)).rejects.toThrow();

    const [carol] = await scenario.addPlayersWithApps([appSource]);
    const carolConversation = await createConversationCell(carol, networkSeed, alice.agentPubKey, created);
    await dhtSync([alice, bob, carol], aliceConversation.cell_id[0]);
    await expect(
      carolConversation.callZome({ zome_name: "relay", fn_name: "create_membership", payload: null }),
    ).rejects.toThrow();
  });
});

test('a non-owner cannot close a conversation', async () => {
  await runScenario(async scenario => {
    const [alice, bob] = await scenario.addPlayersWithApps([appSource, appSource]);
    await scenario.shareAllAgents();
    const networkSeed = uuidv4();
    const created = Date.now();
    await createConversationCell(alice, networkSeed, alice.agentPubKey, created);
    const bobConversation = await createConversationCell(bob, networkSeed, alice.agentPubKey, created);

    await expect(
      bobConversation.callZome({ zome_name: "relay", fn_name: "close_conversation", payload: null }),
    ).rejects.toThrow();
  });
});

test('get_closed_at reports when the conversation was closed', async () => {
  await runScenario(async scenario => {
    const [alice, bob] = await scenario.addPlayersWithApps([appSource, appSource]);
    await scenario.shareAllAgents();
    const networkSeed = uuidv4();
    const created = Date.now();
    const aliceConversation = await createConversationCell(alice, networkSeed, alice.agentPubKey, created);
    const bobConversation = await createConversationCell(bob, networkSeed, alice.agentPubKey, created);

    assert.equal(
      await bobConversation.callZome({ zome_name: "relay", fn_name: "get_closed_at", payload: null }),
      null,
    );

    await aliceConversation.callZome({ zome_name: "relay", fn_name: "close_conversation", payload: null });
    await dhtSync([alice, bob], aliceConversation.cell_id[0]);

    const closedAt: number | null = await bobConversation.callZome({
      zome_name: "relay",
      fn_name: "get_closed_at",
      payload: null,
    });
    assert.ok(closedAt !== null);
    await expect(
      aliceConversation.callZome({ zome_name: "relay", fn_name: "add_member", payload: bob.agentPubKey }),
    ).rejects.toThrow("This conversation is closed");
  });
});
