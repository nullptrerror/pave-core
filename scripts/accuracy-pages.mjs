// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

// How much of what is wrong on a real page PAVE finds, for docs/accuracy.md.
//
// accuracy/pages.json has pages with everything that somebody saw there, written down without a look
// at a report. Each kind of mistake names the findings that say the same. A finding about something
// else on the same page does not count. `veraPDF` names its rules in the same way.
//
// The pages were drawn in sets. Rules are written with a look at what PAVE misses, so the newest set
// is the fair measure for all versions before its drawing: no rule can have been made for it.

import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { areaOf, isSame, orderOf, placeOf, sharedArea } from './accuracy-judged.mjs';

const PAGES = fileURLToPath(new URL('../accuracy/pages.json', import.meta.url));

export const readPages = () => JSON.parse(readFileSync(PAGES, 'utf8'));

/** What can happen to a mistake, from the best to the worst. */
export const OUTCOMES = ['found', 'unplaced', 'missed'];

const isNamed = (id, findings) => findings.some((one) => (one.endsWith('*') ? id.startsWith(one.slice(0, -1)) : id === one));

/** Whether at least half of the smaller box is in the other one. */
const isThere = (a, b) => sharedArea(a, b) >= 0.5 * Math.min(areaOf(a), areaOf(b));

/** The findings about a page and those about the document as a whole, each with its kind. */
function findingsOn(page, file, issues) {
  return issues.filter(({ status }) => status !== 'not-checked').flatMap(({ id, occurrences }) => occurrences
    .map((occurrence) => ({ id, ...placeOf(file, occurrence) }))
    .filter((place) => (place.page ? place.page === page : !place.element)));
}

/**
 * The mistakes of each page with what PAVE says about them. `found` has a finding at the place of the
 * mistake. `unplaced` has one that is about the whole page or document, such as "no headings", so
 * somebody still has to look for the place. `rest` are the findings that match no mistake.
 */
export function judgedPages(kinds, pages, documents) {
  return pages.map(({ file, page, mistakes, ...rest }) => {
    if (!documents.has(file)) throw new Error(`accuracy/pages.json has ${file}, which is not in accuracy/documents.json`);
    const findings = findingsOn(page, file, documents.get(file));
    const about = mistakes.map((mistake) => findings.filter(({ id }) => isNamed(id, kinds[mistake.kind].findings)));
    const places = mistakes.map((mistake) => ({ file, page, bounds: mistake.bounds }));
    const used = new Set();
    const judged = mistakes.map((mistake, i) => {
      const own = about[i].filter((finding) => {
        if (!finding.bounds || !isThere(finding.bounds, mistake.bounds)) return false;
        // One that fits another mistake is about that one, even if this one is around it.
        return isSame(finding, places[i]) || !places.some((place, j) => about[j].includes(finding) && isSame(finding, place));
      });
      const others = about[i].filter(({ bounds }) => !bounds);
      const outcome = own.length ? 'found' : others.length ? 'unplaced' : 'missed';
      const by = own.length ? own : others;
      by.forEach((finding) => used.add(finding));
      return { ...mistake, outcome, by: [...new Set(by.map(({ id }) => id))].sort() };
    });
    return { file, page, ...rest, mistakes: judged, rest: findings.filter((finding) => finding.page && !used.has(finding)) };
  });
}

/**
 * Whether PAVE and veraPDF name such a mistake anywhere in their reports about the document. That is
 * the same question for both, because veraPDF names objects and no places. All its results are
 * failures of PDF/UA, which are `fails` for PAVE. `rules` has those of veraPDF for each document, or
 * null for one that it cannot read.
 */
export function namedMistakes(kinds, pages, documents, rules) {
  return pages.flatMap(({ file, page, mistakes }) => mistakes.map(({ kind, bounds, what }) => {
    if (rules[file] === undefined) throw new Error(`accuracy/verapdf.json has no result for ${file}. Run scripts/accuracy-verapdf.mjs.`);
    const { findings, veraPDF = [] } = kinds[kind];
    const own = documents.get(file).filter(({ id, status }) => status !== 'not-checked' && isNamed(id, findings));
    const fails = own.some(({ status, standards }) => status === 'failed' && standards.includes('pdfua'));
    return { file, page, kind, bounds, what, fails, names: own.length > 0, veraPDF: Boolean(rules[file]?.some((rule) => veraPDF.includes(rule))), isUnread: !rules[file] };
  }));
}

/** The figures of each set: `pages1` has the pages that were drawn first. */
export function figuresOfPages(sets) {
  return Object.fromEntries(sets.map(({ pages }, i) => [`pages${i + 1}`, { commit: idOfPages(pages), totals: totalsOfPages(pages) }]));
}

/** What a line of the history has for each set, from the first one to the newest. */
export function pagesOfLine(line) {
  const sets = [];
  while (line[`pages${sets.length + 1}`]) sets.push(line[`pages${sets.length + 1}`]);
  return sets;
}

/** What the last version before a drawing finds on its pages. No rule can have been made for them. */
export function whenDrawn(history, drawn, set) {
  const before = history.filter(({ date }) => date <= drawn);
  return before.length ? pagesOfLine(before.at(-1))[set] : undefined;
}

export function totalsOfPages(pages) {
  const mistakes = pages.flatMap((page) => page.mistakes);
  const count = (outcome) => mistakes.filter((mistake) => mistake.outcome === outcome).length;
  const outcomes = Object.fromEntries(OUTCOMES.map((outcome) => [outcome, count(outcome)]));
  return { pages: pages.length, ...outcomes, checked: pages.filter(({ checked }) => checked).length };
}

/** Changes with each page and mistake, so that a line of the history says which ones it counts. */
export const idOfPages = (pages) => orderOf(pages.map(({ file, page, mistakes, checked }) => ({
  file, page, mistakes: mistakes.map(({ kind, bounds, what }) => ({ kind, bounds, what })), ...(checked && { checked }),
}))).slice(0, 7);
