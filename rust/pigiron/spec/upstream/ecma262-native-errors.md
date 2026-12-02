---
id: ecma262-native-errors
kind: upstream
source: ecmascript:spec.html
section: Error Objects
lines: 31817-32125
sha256: 3fcb46e832515282ae00d712dc9b7513b65cf3b5f0b63149525151926b48a9f3
affects: [language, realm, intrinsic-manifest-v12]
---

The Error and NativeError functions use the active constructor when NewTarget is undefined.
They create branded instances, convert non-undefined messages to strings, and install an own
cause when options has that property. AggregateError additionally consumes an iterable.
Error.prototype.toString gets and converts the name before getting and converting the message.
[Read the pinned language edition.](https://262.ecma-international.org/16.0/#sec-error-objects)
