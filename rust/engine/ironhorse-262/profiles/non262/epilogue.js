if (__profileFailures__.length > 0) {
  throw new Error(__profileFailures__.join("\n"));
}
