import { assert, test } from "vitest";

import { runScenario } from '@holochain-open-dev/tryorama';
import { DirectSignal, Signal, SignalType } from '@holochain/client';

const testAppPath = process.cwd() + '/../workdir/relay.happ';
const appSource = { appBundleSource: { type: "path", value: testAppPath } };

test('a member receives direct signals, as init grants them', async () => {
  await runScenario(async scenario => {
    const [alice, bob] = await scenario.addPlayersWithApps([appSource, appSource]);
    await scenario.shareAllAgents();

    // Any zome call runs init on Bob's cell, which commits the grant.
    await bob.cells[0].callZome({
      zome_name: "relay",
      fn_name: "get_config",
      payload: { input: null, local: true },
    });

    const received = new Promise<DirectSignal>(resolve => {
      bob.appWs.on("signal", (signal: Signal) => {
        if (signal.type === SignalType.AppDirect) resolve(signal.value);
      });
    });

    // Delivery is best effort, so send until the connection is up.
    const payload = new TextEncoder().encode("ping");
    let signal: DirectSignal | undefined;
    for (let attempt = 0; attempt < 30 && !signal; attempt++) {
      await alice.appWs.sendDirectSignal({
        dna_hash: alice.cells[0].cell_id[0],
        agents: [bob.agentPubKey],
        signal: payload,
      });
      signal = await Promise.race([
        received,
        new Promise<undefined>(resolve => setTimeout(resolve, 1000)),
      ]);
    }

    assert.ok(signal, "Bob received no direct signal");
    assert.deepEqual(signal.from_agent, alice.agentPubKey);
    assert.deepEqual(new Uint8Array(signal.signal), payload);
  });
});
