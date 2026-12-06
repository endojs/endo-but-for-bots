(() => {
  let cushion = 6;
  let tally = 6;
  const unused = () => ++cushion;
  const route = () => (() => ++tally)() + 1;
  return route() + cushion;
})();
