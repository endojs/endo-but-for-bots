// @ts-check
/**
 * The store the daemon runs over, as types: a filesystem implementation
 * (`store-fs.js`) and an in-memory one for tests (`store-memory.js`) each
 * satisfy them.
 */

/**
 * The daemon-side record of one endpoint session: export records,
 * resolver obligations, and the answer epoch
 * (worker-session-records.js).
 *
 * @typedef {Record<string, any>} TablesRecord
 */

/**
 * @typedef {object} WorkerCrashRecord
 * @property {number} index the highest absolute journal index a crash has
 *   interrupted: the frame being delivered, or the next one to deliver when
 *   the incarnation crashed before reaching any
 * @property {number} attempts crashes in a row without delivering past
 *   `index`
 * @property {string} reason the latest crash, for inspection
 */

/**
 * @typedef {object} WorkerSnapshot
 * @property {unknown} ref the engine's snapshot reference
 * @property {number} [cut] the absolute journal index subsumed by the snapshot
 * @property {string} [token] the committed token for an incremental snapshot
 */

/**
 * @typedef {object} WorkerPendingSnapshot
 * @property {string} ref the stable reference to the incremental heap
 * @property {string} token the reserved successor token
 * @property {number} cut the absolute journal index the successor subsumes
 * @property {number} outboundBase the outbound sequence base of the successor
 * @property {string} hubDelivery the highest hub delivery subsumed by the successor
 */

/**
 * @typedef {object} WorkerMeta
 * @property {string} [debugLabel] optional human-readable label; used
 *   only in diagnostics, never as an identifier
 * @property {string} [allocationKey] host-generated key for retrying an
 *   interrupted allocation while this worker exists
 * @property {string} [startNotify] the daemon's own publication secret for
 *   the object it calls `started()` on at every startup; minted by the
 *   daemon and never handed out. The delivery is the wake — nothing
 *   else is needed, because waking a vat runs none of its code anyway, and the
 *   publication is already a retention root
 * @property {boolean} [ephemeral] this worker's heap is not a recovery
 *   baseline: the next daemon startup retires it instead of restoring it, so
 *   whatever it held dies with the process that held it
 * @property {string} [failure] why this worker was given up on: a
 *   deterministic halt, or a run of crashes without progress; retained for
 *   inspection
 * @property {WorkerCrashRecord} [crash] crashes since this worker last made
 *   progress, kept here so that a supervisor restart does not forget them;
 *   absent once a wake completes
 * @property {string} [hubDelivery] highest hub outbox sequence covered by the snapshot
 * @property {WorkerSnapshot | null} [snapshot] the published engine snapshot
 * @property {WorkerPendingSnapshot} [pendingSnapshot] an incremental checkpoint
 *   intent, selected on recovery only if the heap committed its token
 * @property {number} [outboundBase] count of worker→host OCapN
 *   frames subsumed by the recorded snapshot; frames number from here
 *   (session-lifetime sequence), so the hub's inbound watermark can
 *   drop replay-regenerated duplicates
 */

/**
 * Durable storage for one worker: its CapTP tables record, its inbound
 * message journal, and its metadata (bootstrap slot, engine snapshot ref,
 * resource export records).
 *
 * The journal is indexed by absolute entry number: indices remain stable
 * across truncation, so a snapshot's recorded `journalLength` always
 * names the same suffix.
 *
 * @typedef {object} WorkerStore
 * @property {() => TablesRecord | undefined} getTablesRecord
 * @property {(record: TablesRecord) => void} setTablesRecord
 * @property {() => WorkerMeta} getMeta
 * @property {(meta: WorkerMeta) => void} setMeta
 * @property {(entry: unknown) => void} appendJournal
 * @property {(from?: number) => Array<any>} readJournal entries with
 *   absolute index >= from (entries before the truncation point are gone)
 * @property {() => number} journalLength total absolute entry count
 * @property {() => { length: number, pending: boolean }} [inspectJournal]
 *   last acknowledged absolute end and whether repair is owed, without I/O.
 *   Call only after the journal has been initialized by normal use.
 * @property {(upTo: number) => void} truncateJournal drops entries with
 *   absolute index < upTo; call only after a snapshot covering them is
 *   durably recorded
 */

/**
 * Durable storage for one resumable peer session: one record with its
 * identity, sequence numbers and unacknowledged frames.
 *
 * @typedef {object} SessionStore
 * @property {() => Record<string, any>} getMeta
 * @property {(meta: Record<string, any>) => void} setMeta
 */

/**
 * Content-addressed storage for the bundles a native process loads: each is
 * stored under the SHA-256 hex digest of its bytes, written once and never
 * rewritten, so a digest names the same bytes for as long as it is stored.
 *
 * @typedef {object} ThixotropeStore
 * @property {string} [statePath] filesystem ownership boundary
 * @property {() => any} getHubState the OCapN hub's persisted tables
 * @property {(state: any) => void} setHubState
 * @property {() => Array<string>} listWorkerIds
 * @property {(workerId: string) => WorkerStore} provideWorkerStore
 * @property {(workerId: string) => void} deleteWorker removes the
 *   worker's durable state (tables, journal, meta) entirely
 * @property {() => Array<string>} listSessionTokens
 * @property {(token: string) => SessionStore} provideSessionStore
 * @property {(text: string) => string} putBundle store a bundle under the
 *   digest of its bytes and return that digest; one already stored is left
 *   as it is, since the same bytes are there
 * @property {(digest: string) => string} bundlePath where a stored bundle
 *   is, for the process that loads it; nothing here says it exists
 * @property {(digest: string) => string | undefined} readBundle
 * @property {() => Array<string>} listBundles the digests stored
 * @property {(digest: string) => void} deleteBundle
 */

export {};
