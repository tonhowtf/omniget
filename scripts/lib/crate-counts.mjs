export function wrongCounts(text, members, crates) {
  const wrong = [];
  for (const [said, count, kind] of text.matchAll(/(\d+)\*{0,2} (membros|members|crates)\b/g)) {
    const real = kind === 'crates' ? crates : members;
    if (Number(count) !== real) wrong.push({ said: said.replaceAll('*', ''), real });
  }
  return wrong;
}

export function missingCrates(text, crates) {
  return crates.map((path) => path.split('/').at(-1)).filter((name) => !text.includes(`\`${name}\``));
}
