// @ts-nocheck
/* eslint-disable import/no-relative-packages, @endo/restrict-comparison-operands */

import test from '@endo/ses-ava/prepare-endo.js';

import { E } from '@endo/eventual-send';
import { iterateBytesWriter } from '../../exo-stream/iterate-bytes-writer.js';
import { iterateReader } from '../../exo-stream/iterate-reader.js';
import { thawedBytes } from '../../immutable-arraybuffer/index.js';

import { makeMemoryCas } from '../../platform/src/fs/extended/cas.js';
import { withCachedReads } from '../../platform/src/fs/extended/cached-fs.js';
import { makeInMemoryFilesystem } from '../../platform/src/fs/extended/in-memory.js';
import { makeConnectedPair, settle } from '../../platform/test/_captp-pair.js';

const utf8 = text => new TextEncoder().encode(text);

const writeBytes = async (writerRef, bytes) => {
  const writer = iterateBytesWriter(writerRef);
  await writer.next(bytes);
  await writer.return();
};

const collectBytes = async readerRef => {
  const chunks = [];
  let total = 0;
  for await (const chunk of iterateReader(readerRef)) {
    const bytes = thawedBytes(chunk);
    chunks.push(bytes);
    total += bytes.length;
  }
  const result = new Uint8Array(total);
  let offset = 0;
  for (const chunk of chunks) {
    result.set(chunk, offset);
    offset += chunk.length;
  }
  return result;
};

const populateFile = async (filesystem, name, contents) => {
  const root = await E(filesystem).root();
  const opened = await E(root).create(name, {});
  await writeBytes(await E(opened).write(0n), utf8(contents));
  await E(opened).close();
};

const findReturnIndex = (transcript, call) =>
  transcript.findIndex(
    event =>
      event.type === 'CTP_RETURN' &&
      event.answerID === call.questionID &&
      event.from === call.to &&
      event.to === call.from,
  );

test('CapTP returns stream calls before resolving their promise arguments', async t => {
  const innerFilesystem = makeInMemoryFilesystem();
  await populateFile(innerFilesystem, 'greet.txt', 'hello, world');
  const { bootstrapRef, transcript } = makeConnectedPair(innerFilesystem);
  const filesystem = withCachedReads(bootstrapRef, makeMemoryCas());

  await E(filesystem).root();
  const root = await E(filesystem).root();
  const file = await E(root).lookup('greet.txt');
  const openFile = await E(file).open({ read: true });
  const reader = await E(openFile).read(0n, 64n);
  await collectBytes(reader);
  await settle(20);

  const streamCalls = transcript.filter(
    event => event.type === 'CTP_CALL' && event.method === 'stream',
  );
  t.is(streamCalls.length, 3);
  const [callerDrainCall, backgroundPopulateCall, watcherDrainCall] =
    streamCalls;
  const watcherDrainAt = transcript.indexOf(watcherDrainCall);
  const laterResolves = transcript
    .map((event, index) => ({ event, index }))
    .filter(
      ({ event, index }) =>
        index > watcherDrainAt &&
        event.type === 'CTP_RESOLVE' &&
        event.from === 'left' &&
        event.to === 'right',
    );
  t.true(laterResolves.length >= 2);
  t.true(
    findReturnIndex(transcript, callerDrainCall) < laterResolves[0].index,
    'caller-drain CTP_RETURN precedes its following CTP_RESOLVE',
  );
  t.true(
    findReturnIndex(transcript, backgroundPopulateCall) <
      laterResolves[1].index,
    'background-populate CTP_RETURN precedes its following CTP_RESOLVE',
  );
});
