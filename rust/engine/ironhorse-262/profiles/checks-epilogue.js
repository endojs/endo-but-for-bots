if (__failures__.length > 0) {
  throw new Error(__failures__.length + " failing checks:\n" + __failures__.join("\n"));
}
