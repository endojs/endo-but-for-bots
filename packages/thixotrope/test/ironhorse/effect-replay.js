// @ts-check
import { syrupCodec } from '@endo/ocapn/syrup';

/** @param {Uint8Array} bytes */
export const readDelivery = bytes => {
  const reader = syrupCodec.makeReader(bytes);
  reader.enterRecord();
  if (reader.readSelectorAsString() !== 'op:deliver') return undefined;
  reader.enterRecord();
  reader.readSelectorAsString();
  reader.readInteger();
  reader.exitRecord();
  reader.enterList();
  if (reader.peekListEnd() || reader.peekTypeHint() !== 'number-prefix') {
    return undefined;
  }
  const selector = reader.readTypeAndMaybeValue();
  if (selector.type !== 'selector') return undefined;
  return { method: selector.value, reader };
};
harden(readDelivery);

/** @param {Uint8Array} bytes */
export const readMarker = bytes => {
  const delivery = readDelivery(bytes);
  if (delivery?.method !== 'appendMarker') return undefined;
  const { reader } = delivery;
  const name = reader.readString();
  const count = reader.readInteger();
  reader.exitList();
  return { name, count };
};
harden(readMarker);
