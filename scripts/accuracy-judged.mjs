// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

// How often findings are right that no other program reports, for docs/accuracy.md.
//
// Such a finding says what a page shows or means, so somebody has to look at it. For each kind, a
// sample of its places in the real documents is judged in accuracy/judged.json. The sample does not
// depend on what is easy to judge: a hash of the names gives the order of the places.

import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const JUDGED = fileURLToPath(new URL('../accuracy/judged.json', import.meta.url));

/** So many places of each kind are judged, and so many of them in one document. */
export const PLACES = 10;
export const IN_ONE_DOCUMENT = 3;

export const readJudged = () => JSON.parse(readFileSync(JUDGED, 'utf8'));

/** Whether veraPDF cannot say anything about it: a warning, advice, or only about WCAG. */
const isOnlyInPave = ({ status, standards }) => status === 'warning' || (status === 'failed' && !standards.includes('pdfua'));

/** The name of a document in the files of `accuracy`. */
export const nameOf = (source, path) => `${new URL(source).pathname.slice(1)}/${path}`;

/** The names of all documents, in the order of `sources`. */
export const namesOf = (sources) => sources.flatMap(({ source, files }) => Object.keys(files).map((path) => nameOf(source, path)));

/** All documents as names with their findings. `reports` has the order of `sources`. */
export const reportsByName = (sources, reports) => new Map(namesOf(sources).map((name, i) => [name, reports[i] ?? []]));

/** The place of an occurrence. Its box has the left, bottom, right and top side. */
export function placeOf(file, { pageNumber, bounds, element, context }) {
  const place = { file };
  if (pageNumber) place.page = pageNumber;
  if (bounds) place.bounds = [bounds.left, bounds.bottom, bounds.right, bounds.top].map(Math.round);
  if (element) place.element = element.path;
  if (context) place.context = context;
  return place;
}

export const orderOf = (...parts) => createHash('sha1').update(JSON.stringify(parts)).digest('hex');
const byOrder = (list, order) => list.map((item) => [order(item), item]).sort(([a], [b]) => (a < b ? -1 : 1)).map(([, item]) => item);

/** The places of each kind that stands for what a page shows, as a map from the kind to its documents. */
export function placesOfKinds(documents, facts) {
  const isFact = (id) => facts.some((fact) => (fact.endsWith('*') ? id.startsWith(fact.slice(0, -1)) : id === fact));
  const kinds = new Map();
  for (const [file, issues] of documents) {
    for (const issue of issues.filter((one) => isOnlyInPave(one) && !isFact(one.id))) {
      if (!kinds.has(issue.id)) kinds.set(issue.id, []);
      kinds.get(issue.id).push(issue.occurrences.map((occurrence) => placeOf(file, occurrence)));
    }
  }
  return new Map([...kinds].sort(([a], [b]) => (a < b ? -1 : 1)));
}

/** The first places of each document, then the second ones, and so on. Copies of a document count once. */
export function sampleOf(id, ofDocuments) {
  const ordered = byOrder(ofDocuments, ([place]) => orderOf(id, place.file))
    .map((places) => byOrder(places, ({ context: _, ...place }) => orderOf(id, place)));
  const seen = new Set();
  const sample = [];
  for (let turn = 0; turn < IN_ONE_DOCUMENT; turn += 1) {
    for (const place of ordered.map((places) => places[turn]).filter(Boolean)) {
      const { file: _, ...rest } = place;
      const key = JSON.stringify(rest);
      if (sample.length < PLACES && !seen.has(key)) sample.push(place);
      seen.add(key);
    }
  }
  return sample;
}

export const areaOf = ([left, bottom, right, top]) => Math.max(0, right - left + 1) * Math.max(0, top - bottom + 1);

/** The area that two boxes have in common. */
export function sharedArea(a, b) {
  return areaOf(a.map((side, i) => (i < 2 ? Math.max : Math.min)(side, b[i])));
}

/** Whether two places are the same one, even if a newer version draws its box in another way. */
export function isSame(a, b) {
  if (a.file !== b.file || a.page !== b.page) return false;
  if (!a.bounds || !b.bounds) return a.element === b.element;
  return sharedArea(a.bounds, b.bounds) >= 0.5 * Math.max(areaOf(a.bounds), areaOf(b.bounds));
}

/**
 * The judgements of each kind together with a scan. `right` and `wrong` are still reported, `lost` and
 * `solved` are right and wrong ones that are not, and `open` are places of the sample without one.
 * `checked` has those that a person has looked at.
 */
export function judgedKinds({ facts, judged }, documents) {
  const kinds = placesOfKinds(documents, facts);
  const ids = [...new Set([...kinds.keys(), ...Object.keys(judged)])].sort();
  return ids.map((id) => {
    const ofDocuments = kinds.get(id) ?? [];
    const own = judged[id] ?? [];
    const isReported = (place) => ofDocuments.some((places) => places[0].file === place.file && places.some((one) => isSame(one, place)));
    const named = (is) => own.filter((place) => place.is === is);
    const [right, wrong] = [named('right'), named('wrong')];
    return {
      id,
      documents: ofDocuments.length,
      places: ofDocuments.reduce((sum, places) => sum + places.length, 0),
      right: right.filter(isReported),
      wrong: wrong.filter(isReported),
      unclear: named('unclear').filter(isReported),
      lost: right.filter((place) => !isReported(place)),
      solved: wrong.filter((place) => !isReported(place)),
      open: sampleOf(id, ofDocuments).filter((place) => !own.some((one) => isSame(one, place))),
      checked: own.filter((place) => place.checked),
    };
  });
}

/** Changes with each judgement, so that a line of the history says which ones it counts. */
export const idOfJudged = (judged) => orderOf(judged).slice(0, 7);

const PARTS = ['right', 'wrong', 'unclear', 'lost', 'solved', 'open', 'checked'];

export const totalsOfJudged = (kinds) => Object.fromEntries(PARTS.map((part) => [part, kinds.reduce((sum, kind) => sum + kind[part].length, 0)]));
