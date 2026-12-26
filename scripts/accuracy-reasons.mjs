// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

// Why a test file is judged wrongly, and why PAVE and veraPDF differ on a real document.
//
// accuracy/reasons.json has what we know. This file puts it together with the results: what is known,
// what is still to solve, and what nobody has looked at. A reason never changes a figure.

import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const REASONS = fileURLToPath(new URL('../accuracy/reasons.json', import.meta.url));
const NOT_RIGHT = ['other', 'missed', 'alarm'];

export const readReasons = () => JSON.parse(readFileSync(REASONS, 'utf8'));

const isNamed = (path, name) => path === name || path.endsWith(`/${name}`);

/**
 * Each reason with its files as [set, path, outcome], the files without a reason (`unknown`), and the
 * names that no longer stand for one file that is judged wrongly (`old`).
 */
export function reasonsOfFiles(reasons, results) {
  const wrong = Object.entries(results).flatMap(([set, { files }]) => Object.entries(files)
    .filter(([, [outcome]]) => NOT_RIGHT.includes(outcome))
    .map(([path, outcome]) => [set, path, outcome]));
  const old = [];
  const known = reasons.map((reason) => ({
    ...reason,
    places: reason.files.flatMap((name) => {
      const places = wrong.filter(([, path]) => isNamed(path, name));
      if (places.length !== 1) old.push(places.length ? `${name} (it stands for ${places.length} files, so add the folder)` : name);
      return places;
    }),
  }));
  const seen = new Set(known.flatMap(({ places }) => places));
  return { known, unknown: wrong.filter((place) => !seen.has(place)), old };
}

/** All differences as { only, clause, findings, source, commit, path }. */
function differencesOf({ sources }) {
  return sources.flatMap(({ source, commit, files }) => Object.entries(files).flatMap(([path, file]) => {
    const entries = ['verapdf', 'pave'].flatMap((only) => file[only].map((entry) => [only, entry]));
    return entries.map(([only, entry]) => {
      const [clause, ...findings] = entry.split(/,? /);
      return { only, clause, findings, source, commit, path };
    });
  }));
}

/**
 * The same for the differences to veraPDF. A clause that only fails in veraPDF is known by the
 * document, and one that only fails in PAVE by its findings. If its reason also names documents, it
 * only holds for these.
 */
export function reasonsOfDocuments(reasons, documents) {
  const differences = differencesOf(documents);
  const known = reasons.map((reason) => ({ files: [], findings: [], ...reason, places: [] }));
  const unknown = [];
  const same = (a, b) => a.only === b.only && a.clause === b.clause;
  for (const difference of differences) {
    const { path, findings } = difference;
    const isOfFile = ({ files }) => files.some((name) => isNamed(path, name));
    const own = known.filter((reason) => same(reason, difference) && (!reason.files.length || isOfFile(reason)));
    const isKnown = findings.every((id) => own.some((reason) => reason.findings.includes(id)));
    const reason = findings.length
      ? isKnown && own.find((one) => one.findings.includes(findings[0]))
      : own.find(isOfFile);
    (reason ? reason.places : unknown).push(difference);
  }
  const old = known.flatMap((reason) => {
    const own = differences.filter((difference) => same(reason, difference));
    const names = reason.files.filter((name) => !own.some(({ path }) => isNamed(path, name)));
    const ids = reason.findings.filter((id) => !own.some(({ findings }) => findings.includes(id)));
    return [...names, ...ids].map((name) => `${name} (${reason.clause})`);
  });
  return { known, unknown, old };
}

/** Both, for the page. A solved file or difference must lose its reason. */
export function currentReasons(results, documents) {
  const reasons = readReasons();
  const found = { files: reasonsOfFiles(reasons.files, results), documents: reasonsOfDocuments(reasons.documents, documents) };
  const old = [...found.files.old, ...found.documents.old];
  if (old.length) throw new Error(`Solved! Delete this in accuracy/reasons.json, and run it again:\n${old.map((name) => `- ${name}`).join('\n')}`);
  return found;
}
