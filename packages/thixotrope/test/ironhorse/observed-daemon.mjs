// @ts-check
import harden from '@endo/harden';
import { registerHooks } from 'node:module';

import { withBatchObserver } from './observed-hub.mjs';

/** @import { BatchObserver } from './observed-hub.mjs' */

// Only the forked test daemon sees this wrapper. Load the original hub in
// observed-hub.mjs and redirect just the daemon's import during linking.
const daemonURL = new URL('../../src/core/daemon.js', import.meta.url).href;
const observedURL = new URL('./observed-hub.mjs', import.meta.url).href;
const loadDaemon = async () => {
  let linked = false;
  const hook = registerHooks({
    resolve(specifier, context, next) {
      if (context.parentURL === daemonURL && specifier === '../net/hub.js') {
        linked = true;
        return { shortCircuit: true, url: observedURL };
      }
      return next(specifier, context);
    },
  });
  const daemon = await import('../../src/core/daemon.js').finally(() =>
    hook.deregister(),
  );
  if (!linked) throw Error('Failed to observe the daemon hub boundary');
  return daemon.makeThixotropeDaemon;
};
const makeDaemon = await loadDaemon();

/**
 * @param {Parameters<typeof makeDaemon>[0]} powers
 * @param {Parameters<typeof makeDaemon>[1] & {observeWorkerBatch?: BatchObserver}} options
 */
export const makeThixotropeDaemon = (powers, options) => {
  const { observeWorkerBatch, ...rest } = options;
  const build = () => makeDaemon(powers, rest);
  return observeWorkerBatch
    ? withBatchObserver(observeWorkerBatch, build)
    : build();
};
harden(makeThixotropeDaemon);
