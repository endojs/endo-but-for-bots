// All three Scripts emit exactly one byte vector.
//
// Each state contains seven five-byte records in receiver declaration order.
// A record lists length, then (value, descriptor) pairs for indices 0 and 1.
// Values are a=1, b=2, c=3. A missing own property is (0, 0).
// A present descriptor sets bit 3, so even a present item with no attributes
// differs from a missing one. Writable, enumerable, configurable use bits 0,
// 1, 2. Thus ordinary items use 15, read-only items 14, sealed items 11,
// and frozen items 10.
// The mutation script places outcome bytes between its before and after
// states. They encode false=0, successful expected result=1, TypeError=2,
// and any other exception=255. The const outcome is followed by its value.
// An unrecognized item value is encoded as 255.

pub const STEPS: [(&str, &str, &[u8]); 3] = [
    (
        "seed-attributes",
        r#""use strict";
{
  const rhs = "b";
  const dense = [];
  dense[0] = rhs;
  const hole = new Array(1);
  hole[0] = rhs;
  const indexed = [];
  indexed[0] = rhs;
  indexed[1] = "a";
  const literal = ["b", "a"];
  const readonly = ["b", "a"];
  Object.defineProperty(readonly, "0", {
    value: "b",
    writable: false,
    enumerable: true,
    configurable: true,
  });
  const sealed = [];
  sealed[0] = rhs;
  Object.seal(sealed);
  const frozen = [];
  frozen[0] = rhs;
  Object.freeze(frozen);
  globalThis.arrayAttributeReceivers = [
    dense, hole, indexed, literal, readonly, sealed, frozen,
  ];
  const receivers = globalThis.arrayAttributeReceivers;
  const valueByte = value => {
    switch (value) {
      case "a": return 1;
      case "b": return 2;
      case "c": return 3;
      default: return 255;
    }
  };
  const record = bytes => {
    for (const array of receivers) {
      bytes.push(array.length);
      for (let index = 0; index < 2; index += 1) {
        const descriptor = Object.getOwnPropertyDescriptor(array, index);
        if (descriptor === undefined) {
          bytes.push(0, 0);
        } else {
          const flags = 8
            | (descriptor.writable ? 1 : 0)
            | (descriptor.enumerable ? 2 : 0)
            | (descriptor.configurable ? 4 : 0);
          bytes.push(valueByte(descriptor.value), flags);
        }
      }
    }
  };
  const bytes = [];
  record(bytes);
  emit(new Uint8Array(bytes));
}
"#,
        &[
            1, 2, 15, 0, 0, // dense
            1, 2, 15, 0, 0, // hole
            2, 2, 15, 1, 15, // indexed sort
            2, 2, 15, 1, 15, // literal sort
            2, 2, 14, 1, 15, // read-only
            1, 2, 11, 0, 0, // sealed
            1, 2, 10, 0, 0, // frozen
        ],
    ),
    (
        "mutate-attributes",
        r#""use strict";
{
  const receivers = globalThis.arrayAttributeReceivers;
  const valueByte = value => {
    switch (value) {
      case "a": return 1;
      case "b": return 2;
      case "c": return 3;
      default: return 255;
    }
  };
  const record = bytes => {
    for (const array of receivers) {
      bytes.push(array.length);
      for (let index = 0; index < 2; index += 1) {
        const descriptor = Object.getOwnPropertyDescriptor(array, index);
        if (descriptor === undefined) {
          bytes.push(0, 0);
        } else {
          const flags = 8
            | (descriptor.writable ? 1 : 0)
            | (descriptor.enumerable ? 2 : 0)
            | (descriptor.configurable ? 4 : 0);
          bytes.push(valueByte(descriptor.value), flags);
        }
      }
    }
  };
  const bytes = [];
  record(bytes);
  const [dense, hole, indexed, literal, readonly, sealed, frozen] = receivers;
  const outcome = operation => {
    try {
      return operation() ? 1 : 0;
    } catch (error) {
      return error instanceof TypeError ? 2 : 255;
    }
  };
  const reassigned = "a";
  const constResult = outcome(() => (reassigned = "c") === "c");
  bytes.push(
    outcome(() => (dense[0] = "c") === "c"),
    outcome(() => delete hole[0]),
    outcome(() => indexed.sort() === indexed),
    outcome(() => literal.sort() === literal),
    outcome(() => (readonly[0] = "b") === "b"),
    outcome(() => readonly.sort() === readonly),
    outcome(() => (sealed[0] = "c") === "c"),
    outcome(() => delete sealed[0]),
    outcome(() => (frozen[0] = "c") === "c"),
    outcome(() => delete frozen[0]),
    constResult,
    valueByte(reassigned),
  );
  record(bytes);
  emit(new Uint8Array(bytes));
}
"#,
        &[
            1, 2, 15, 0, 0, // dense
            1, 2, 15, 0, 0, // hole
            2, 2, 15, 1, 15, // indexed sort
            2, 2, 15, 1, 15, // literal sort
            2, 2, 14, 1, 15, // read-only
            1, 2, 11, 0, 0, // sealed
            1, 2, 10, 0, 0, // frozen
            // Dense write, hole delete, indexed sort, literal sort.
            1, 1, 1, 1, // Read-only same-value write and sort.
            2, 2, // Sealed write and delete, frozen write and delete.
            1, 2, 2, 2, // Const reassignment and surviving value.
            2, 1, 1, 3, 15, 0, 0, // dense
            1, 0, 0, 0, 0, // hole
            2, 1, 15, 2, 15, // indexed sort
            2, 1, 15, 2, 15, // literal sort
            2, 2, 14, 1, 15, // read-only
            1, 3, 11, 0, 0, // sealed
            1, 2, 10, 0, 0, // frozen
        ],
    ),
    (
        "final-attributes",
        r#""use strict";
{
  const receivers = globalThis.arrayAttributeReceivers;
  const valueByte = value => {
    switch (value) {
      case "a": return 1;
      case "b": return 2;
      case "c": return 3;
      default: return 255;
    }
  };
  const record = bytes => {
    for (const array of receivers) {
      bytes.push(array.length);
      for (let index = 0; index < 2; index += 1) {
        const descriptor = Object.getOwnPropertyDescriptor(array, index);
        if (descriptor === undefined) {
          bytes.push(0, 0);
        } else {
          const flags = 8
            | (descriptor.writable ? 1 : 0)
            | (descriptor.enumerable ? 2 : 0)
            | (descriptor.configurable ? 4 : 0);
          bytes.push(valueByte(descriptor.value), flags);
        }
      }
    }
  };
  const bytes = [];
  record(bytes);
  emit(new Uint8Array(bytes));
}
"#,
        &[
            1, 3, 15, 0, 0, // dense
            1, 0, 0, 0, 0, // hole
            2, 1, 15, 2, 15, // indexed sort
            2, 1, 15, 2, 15, // literal sort
            2, 2, 14, 1, 15, // read-only
            1, 3, 11, 0, 0, // sealed
            1, 2, 10, 0, 0, // frozen
        ],
    ),
];
