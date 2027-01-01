// @ts-check

import { Fail } from '@endo/errors';

/** Finite runaway-loop guard, not a provider or model-context limit. */
export const DEFAULT_MAX_TOOL_ROUNDS = 1024;
harden(DEFAULT_MAX_TOOL_ROUNDS);

/**
 * Run the provider/tool state machine shared by FAE and Floot.
 *
 * Persistence, wire encoding, streaming, and inbox policy stay in the caller.
 * This engine owns the invariant that each model response is followed by all
 * of its tool results before another model call, and that a toolless response ends
 * the turn unless the caller commits a repair within the same round budget.
 *
 * @param {object} options
 * @param {string} options.leafId
 * @param {number} options.maxRounds
 * @param {AbortSignal} [options.signal] Fence late provider outcomes and further tool admission.
 * @param {(round: number) => Promise<any>} options.getTools
 * @param {(leafId: string, tools: any, round: number) => Promise<{leafId: string, messages: readonly any[]}>} options.getContext A selected context snapshot; checkpoint selection may advance the durable head.
 * @param {(context: readonly any[], tools: any, round: number) => Promise<{ message?: any }>} options.invoke
 * @param {(message: any) => readonly any[]} options.getToolCalls
 * @param {(calls: readonly any[], tools: any, round: number) => Promise<any>} options.runTools
 * @param {(leafId: string, message: any, results: any) => Promise<string>} options.commitStep
 * @param {(message: any) => string | undefined} [options.getRepair]
 * @param {(leafId: string, message: any, repair?: string) => Promise<string>} options.commitFinal
 */
export const runAgenticTurn = async ({
  leafId,
  maxRounds,
  signal,
  getTools,
  getContext,
  invoke,
  getToolCalls,
  runTools,
  commitStep,
  getRepair,
  commitFinal,
}) => {
  (Number.isInteger(maxRounds) && maxRounds > 0) ||
    Fail`agentic turn maxRounds must be a positive integer`;
  let currentLeafId = leafId;
  await null;
  for (let round = 0; round < maxRounds; round += 1) {
    signal?.throwIfAborted();
    // eslint-disable-next-line no-await-in-loop
    const tools = await getTools(round);
    signal?.throwIfAborted();
    // eslint-disable-next-line no-await-in-loop
    const snapshot = await getContext(currentLeafId, tools, round);
    currentLeafId = snapshot.leafId;
    signal?.throwIfAborted();
    // eslint-disable-next-line no-await-in-loop
    const outcome = await invoke(snapshot.messages, tools, round);
    signal?.throwIfAborted();
    if (!outcome.message) {
      return harden({
        answered: false,
        exhausted: false,
        leafId: currentLeafId,
      });
    }
    const calls = getToolCalls(outcome.message);
    if (calls.length === 0) {
      const repair = getRepair?.(outcome.message);
      // eslint-disable-next-line no-await-in-loop
      currentLeafId = await commitFinal(currentLeafId, outcome.message, repair);
      if (!repair) {
        return harden({
          answered: true,
          exhausted: false,
          leafId: currentLeafId,
          message: outcome.message,
        });
      }
    } else {
      // eslint-disable-next-line no-await-in-loop
      const results = await runTools(calls, tools, round);
      // eslint-disable-next-line no-await-in-loop
      currentLeafId = await commitStep(currentLeafId, outcome.message, results);
    }
  }
  return harden({
    answered: false,
    exhausted: true,
    leafId: currentLeafId,
  });
};
harden(runAgenticTurn);
